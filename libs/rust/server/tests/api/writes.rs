use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::FromRef;
use axum::http::{Extensions, HeaderMap, Method, Request, StatusCode};
use futures_util::future::{BoxFuture, ready};
use futures_util::{FutureExt, StreamExt, stream};
use lorebay_auth::AuthState;
use lorebay_core::{
    Allowance, CallContext, CallOperation, Caller, CallerPolicy, CallerResolver, FileStreams,
    HostRequestKind, KindDecision, KindDecisionAsk, KindOperation, LibraryState, OrgRole,
    PersonError, PreviewError, Refusal, RefusalKind, RequestForm, RouteAsk, TenantKind, Write,
    WriteOperation, tenants_without_creator,
};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_http::{ProblemSettings, apply_problems};
use lorebay_messages::message;
use lorebay_problem::ExitCodes;
use lorebay_server::{AppState, Server, ServerBuilder};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{LocalKeyFile, Root, ScopeKeys, default_blob_store};
use lorebay_types::{Bases, Parts, Released, SystemClock};
use lorebay_web_api::{
    GrantRequest, IssueItem, OpenedGrant, RenewItem, UploadSlots, WebApiState,
    routes as web_api_routes,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::helpers::{
    Commit, Fixture, Records, browser_session, join_space_agent, json_call, oauth_agent_connection,
    observed_library, rollback_library, sign_in_config, sign_in_config_for_namespace,
    users_file_builder, write_users_file,
};
use crate::languages::messages;
use crate::listeners::{configure, serve};

mod approval_erasure;
mod person_requests;
mod removal_freshness;
mod request_departure;

const POLICY_REFUSED_DETAIL: &str = "Policy refused this write.";

pub(super) struct TestHostJoinKind(pub(super) Mutex<Option<String>>);

impl HostRequestKind for TestHostJoinKind {
    fn name(&self) -> &'static str {
        "test.host_join"
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![
            KindDecision {
                operation: KindOperation::Approve,
                label: message!(messages, "ref-approve"),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: message!(messages, "ref-decline"),
                required_parts: Vec::new(),
            },
        ]
    }

    fn route<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Uuid>> {
        let host = self.0.lock().unwrap().clone();
        async move {
            let host = host.ok_or_else(|| anyhow::anyhow!("missing test host person"))?;
            Ok(Uuid::parse_str(&host)?)
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>> {
        ready(Ok(None)).boxed()
    }

    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        ready(Ok(())).boxed()
    }
}

#[derive(Default)]
struct TestCallerPolicy {
    armed: AtomicBool,
    deny_get_knowledge: AtomicBool,
    change_person_asks: AtomicUsize,
}

fn rule_refusal(
    code: &'static str,
    sentence: &'static str,
) -> BoxFuture<'static, anyhow::Result<Allowance>> {
    ready(Ok(Allowance::Refused(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code(code)
            .sentence(sentence)
            .build(),
    )))
    .boxed()
}

impl CallerPolicy for TestCallerPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        caller: &'a lorebay_core::Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        lorebay_core::AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        if call.operation == CallOperation::Write(WriteOperation::ChangePerson) {
            self.change_person_asks.fetch_add(1, Ordering::SeqCst);
        }
        if self.should_refuse_operation(&call.operation) {
            return rule_refusal("test.policy_refused", POLICY_REFUSED_DETAIL);
        }
        ready(Ok(Allowance::Allowed)).boxed()
    }
}

impl TestCallerPolicy {
    fn should_refuse_operation(&self, operation: &CallOperation) -> bool {
        (self.deny_get_knowledge.load(Ordering::SeqCst)
            && *operation == CallOperation::Read("get_knowledge"))
            || (self.armed.load(Ordering::SeqCst)
                && matches!(
                    *operation,
                    CallOperation::Write(
                        WriteOperation::ChangePerson | WriteOperation::RemovePerson
                    )
                ))
    }
}

#[tokio::test]
async fn writes_succeed_through_the_server_on_both_backends() {
    let mut fixture = Fixture::new().await;
    let (router, database) = closable_server(signed_in_builder(&mut fixture)).await;
    let users_file = fixture.config.users_file.clone().unwrap();
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let alice_personal = sign_in_config_for_namespace(fixture.config.clone(), "alice", "alice")
        .await
        .unwrap();
    let bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let carol = sign_in_config(fixture.config.clone(), "carol")
        .await
        .unwrap();
    let space = expect_json(
        &router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":"Bounded team"})),
        (Some(&alice), None),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(space["name"], "Bounded team");
    let space_slug = space["slug"].as_str().unwrap().to_owned();
    expect_problem(
        &router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":"Duplicate slug","slug":&space_slug})),
        (Some(&alice), None),
        (StatusCode::CONFLICT, "space.slug_taken"),
    )
    .await;
    let ids = list_people_ids(&router, &alice).await;
    promote_admin(&fixture, &ids["alice"]).await;
    assert_users_file_refusals(&router, &alice, &ids["bob"]).await;

    close_server(router, database).await;
    let policy = Arc::new(TestCallerPolicy::default());
    let (router, database) = rebuild_accounts_server(&mut fixture, &policy).await;
    assert_eq!(list_people_ids(&router, &alice).await, ids);
    let callers = PeopleCallers {
        alice: &alice,
        alice_personal: &alice_personal,
        bob: &bob,
        carol: &carol,
    };
    let key_k = assert_patch_and_idempotency(&router, &callers, &ids, &policy).await;
    assert_validation_and_not_found(&router, &fixture, &callers, &ids).await;
    let key_k5 = assert_policy_armed(&router, &callers, &ids, &policy, &key_k).await;
    let entry =
        assert_knowledge_policy_isolation(&router, callers.alice, &space_slug, &policy).await;
    assert_removals(&router, &callers, &ids, &space_slug, &key_k5).await;

    close_server(router, database).await;
    assert_restored_cleanup_replay_and_stale_actor(
        &mut fixture,
        &users_file,
        &policy,
        (&callers, &ids, &space_slug, &key_k5),
    )
    .await;
    assert_pin_visibility(&fixture, &users_file, (&space_slug, &entry), &policy).await;
    fixture.close().await;
}

async fn rebuild_accounts_server(
    fixture: &mut Fixture,
    policy: &Arc<TestCallerPolicy>,
) -> (Router, DatabaseConnection) {
    fixture.config.users_file = None;
    closable_server(Server::builder(fixture.config.clone()).caller_policy(policy.clone())).await
}

async fn closable_server(builder: ServerBuilder) -> (Router, DatabaseConnection) {
    let (send, receive) = oneshot::channel();
    let router = builder
        .initialize(move |state: &AppState| {
            let _ = send.send(AuthState::from_ref(state).database.connection().clone());
            Ok(())
        })
        .build()
        .await
        .unwrap();
    (router, receive.await.unwrap())
}

// A dropped router closes SQLite later, and an open meeting that close fails as "database is locked".
async fn close_server(router: Router, database: DatabaseConnection) {
    drop(router);
    database.close().await.unwrap();
}

struct PeopleCallers<'a> {
    alice: &'a str,
    alice_personal: &'a str,
    bob: &'a str,
    carol: &'a str,
}

async fn assert_users_file_refusals(router: &Router, alice: &str, bob_id: &str) {
    let body = expect_problem(
        router,
        (
            Method::DELETE,
            &format!("/api/v1/namespaces/team/people/{bob_id}"),
        ),
        None,
        (Some(alice), None),
        (StatusCode::CONFLICT, "person.users_file"),
    )
    .await;
    assert_eq!(
        body["detail"],
        "Our organization's people come from its Users file, so remove them there."
    );
    assert!(list_people_ids(router, alice).await.contains_key("bob"));

    expect_problem(
        router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":"Key check"})),
        (Some(alice), Some("1")),
        (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    )
    .await;
}

async fn assert_patch_and_idempotency(
    router: &Router,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
    policy: &TestCallerPolicy,
) -> String {
    let bob_id = &ids["bob"];
    let bob_path = format!("/api/v1/namespaces/team/people/{bob_id}");
    let carol_path = format!("/api/v1/namespaces/team/people/{}", ids["carol"]);
    let key_k = Uuid::now_v7().to_string();
    let (status, body) = send_json(
        router,
        Method::PATCH,
        &bob_path,
        Some(json!({"role":"admin"})),
        (Some(callers.alice), Some(&key_k)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({
            "outcome": "done",
            "person": {
                "id": bob_id,
                "username": "bob",
                "name": "bob",
                "role": "admin",
                "removed_at": null,
                "left": null
            }
        })
    );
    assert_eq!(policy.change_person_asks.load(Ordering::SeqCst), 1);

    let key_kb = Uuid::now_v7().to_string();
    let (status, body) = send_json(
        router,
        Method::PATCH,
        &carol_path,
        Some(json!({"name":"Carol Lee"})),
        (Some(callers.bob), Some(&key_kb)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["person"]["name"], "Carol Lee");

    let key_k2 = Uuid::now_v7().to_string();
    let (status, body) = send_json(
        router,
        Method::PATCH,
        &bob_path,
        Some(json!({"role":"member"})),
        (Some(callers.alice), Some(&key_k2)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["person"]["role"], "member");

    assert_patch_replays(router, callers, (&bob_path, &carol_path), (&key_k, &key_kb)).await;
    key_k
}

async fn assert_patch_replays(
    router: &Router,
    callers: &PeopleCallers<'_>,
    paths: (&str, &str),
    keys: (&str, &str),
) {
    let (bob_path, carol_path) = paths;
    let (key_k, key_kb) = keys;
    expect_problem(
        router,
        (Method::PATCH, carol_path),
        Some(json!({"name":"Carol Lee"})),
        (Some(callers.bob), Some(key_kb)),
        (StatusCode::FORBIDDEN, "access.role_not_allowed"),
    )
    .await;

    let body = expect_json(
        router,
        (Method::PATCH, bob_path),
        Some(json!({"role":"admin"})),
        (Some(callers.alice), Some(key_k)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(body["person"]["role"], "member");

    expect_problem(
        router,
        (Method::PATCH, bob_path),
        Some(json!({"role":"member"})),
        (Some(callers.alice), Some(key_k)),
        (StatusCode::UNPROCESSABLE_ENTITY, "idempotency.key_reused"),
    )
    .await;

    let key_k3 = Uuid::now_v7().to_string();
    let s8 = expect_json(
        router,
        (Method::PATCH, bob_path),
        Some(json!({"name":"Bob Park"})),
        (Some(callers.alice), Some(&key_k3)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(s8["person"]["name"], "Bob Park");

    let key_k4 = Uuid::now_v7().to_string();
    let s9 = expect_json(
        router,
        (Method::PATCH, bob_path),
        Some(json!({"name":"Bob Park"})),
        (Some(callers.alice), Some(&key_k4)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(s9, s8);
}

async fn assert_validation_and_not_found(
    router: &Router,
    fixture: &Fixture,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
) {
    let bob_path = format!("/api/v1/namespaces/team/people/{}", ids["bob"]);
    assert_stored_name_refused(router, fixture, callers.alice, &ids["bob"]).await;
    let problem = expect_problem(
        router,
        (Method::PATCH, &bob_path),
        Some(json!({"name":"Bob\0Park"})),
        (Some(callers.alice), None),
        (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "name");
    let detail = problem["errors"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("NUL bytes"));
    for invalid_body in [
        json!({}),
        json!({"role":"owner"}),
        json!({"name":" x"}),
        json!({"nickname":"b"}),
    ] {
        expect_problem(
            router,
            (Method::PATCH, &bob_path),
            Some(invalid_body),
            (Some(callers.alice), None),
            (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
        )
        .await;
    }
    for (content_type, raw, expected) in [
        (
            Some("application/json"),
            "not json",
            (StatusCode::BAD_REQUEST, "validation.malformed"),
        ),
        (
            None,
            "{}",
            (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "validation.unsupported_media_type",
            ),
        ),
    ] {
        let (status, body) = send_request(
            router,
            Method::PATCH,
            &bob_path,
            (content_type, Some(raw)),
            (Some(callers.alice), None),
        )
        .await;
        assert_eq!(status, expected.0, "{body}");
        assert_eq!(body["code"], expected.1);
        assert_eq!(body["exit_code"], 2);
        assert!(body["detail"].as_str().is_some_and(|text| !text.is_empty()));
    }
    assert_fallback_and_extractors(router, callers.alice).await;
    assert_not_found_and_non_admin_patch(router, fixture, callers, ids).await;
}

async fn assert_stored_name_refused(router: &Router, fixture: &Fixture, alice: &str, bob: &str) {
    let database = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap())
        .unwrap()
        .connect_for_migrations()
        .await
        .unwrap();
    let bob_id = Uuid::parse_str(bob).unwrap();
    let stored_name = |name: &str| {
        Query::update()
            .table(Alias::new("space_person"))
            .value(Alias::new("name"), name)
            .and_where(Expr::col(Alias::new("id")).eq(bob_id))
            .to_owned()
    };
    // The API cannot create a person with surrounding whitespace in their name.
    database.execute(&stored_name(" Bob ")).await.unwrap();
    let (status, problem) = send_json(
        router,
        Method::PATCH,
        &format!("/api/v1/namespaces/team/people/{bob}"),
        Some(json!({"role":"admin"})),
        (Some(alice), None),
    )
    .await;
    database.execute(&stored_name("Bob Park")).await.unwrap();
    database.close().await.unwrap();
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["code"], "validation.failed");
    assert_eq!(problem["errors"][0]["field"], "name");
    assert_eq!(problem["errors"][0]["code"], "invalid");
    assert_eq!(
        problem["errors"][0]["detail"],
        PersonError::InvalidName.to_string()
    );
}

async fn assert_fallback_and_extractors(router: &Router, alice: &str) {
    let (status, body) = send_json(
        router,
        Method::GET,
        "/api/v1/namespaces/team/spaces",
        None,
        (Some("forged"), None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "auth.unauthorized");
    assert_eq!(body["detail"], "Sign in to continue.");
    assert_eq!(body["exit_code"], 3);
    for (method, path, expected) in [
        (
            Method::GET,
            "/api/v1/namespaces/unknown/spaces",
            (StatusCode::NOT_FOUND, "not_found.generic"),
        ),
        (
            Method::GET,
            "/api/v1/namespaces/team/spaces/bounded-team/files/F-1/content?unknown=1",
            (StatusCode::BAD_REQUEST, "validation.malformed"),
        ),
        (
            Method::PUT,
            "/api/v1/namespaces/team/spaces",
            (
                StatusCode::METHOD_NOT_ALLOWED,
                "validation.method_not_allowed",
            ),
        ),
    ] {
        expect_problem(router, (method, path), None, (Some(alice), None), expected).await;
    }
    let failing_stream = stream::once(async { Err::<Bytes, _>(io::Error::other("broken body")) });
    let broken_response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/unknown")
                .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
                .body(Body::from_stream(failing_stream))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(broken_response.status(), StatusCode::BAD_REQUEST);
    let broken_body: Value =
        serde_json::from_slice(&to_bytes(broken_response.into_body(), 65536).await.unwrap())
            .unwrap();
    assert_eq!(broken_body["code"], "validation.malformed");
    assert_eq!(broken_body["exit_code"], 2);
    assert_eq!(broken_body["detail"], "Lorebay couldn't read this call.");
}

async fn assert_not_found_and_non_admin_patch(
    router: &Router,
    fixture: &Fixture,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
) {
    let bob_id = &ids["bob"];
    let carol_path = format!("/api/v1/namespaces/team/people/{}", ids["carol"]);
    let random_id = Uuid::now_v7().to_string();
    let personal_id = personal_person_id(fixture, &ids["alice"]).await;
    for path in [
        format!("/api/v1/namespaces/team/people/{random_id}"),
        "/api/v1/namespaces/team/people/not-a-uuid".to_owned(),
        format!("/api/v1/namespaces/team/people/{personal_id}"),
        format!("/api/v1/namespaces/alice/people/{bob_id}"),
    ] {
        expect_problem(
            router,
            (Method::PATCH, &path),
            Some(json!({"name":"Bob"})),
            (Some(callers.alice), None),
            (StatusCode::NOT_FOUND, "not_found.generic"),
        )
        .await;
    }

    expect_problem(
        router,
        (Method::PATCH, &carol_path),
        Some(json!({"name":"Carol"})),
        (Some(callers.bob), None),
        (StatusCode::FORBIDDEN, "access.role_not_allowed"),
    )
    .await;
    expect_problem(
        router,
        (Method::DELETE, &carol_path),
        None,
        (Some(callers.bob), None),
        (StatusCode::FORBIDDEN, "access.role_not_allowed"),
    )
    .await;
    expect_problem(
        router,
        (
            Method::DELETE,
            &format!("/api/v1/namespaces/alice/people/{personal_id}"),
        ),
        None,
        (Some(callers.alice_personal), None),
        (StatusCode::CONFLICT, "tenant.personal_namespace"),
    )
    .await;
}

async fn assert_policy_armed(
    router: &Router,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
    policy: &TestCallerPolicy,
    key_k: &str,
) -> String {
    let bob_path = format!("/api/v1/namespaces/team/people/{}", ids["bob"]);
    let carol_path = format!("/api/v1/namespaces/team/people/{}", ids["carol"]);
    policy.armed.store(true, Ordering::SeqCst);
    let random_id = Uuid::now_v7().to_string();
    let key_k5 = Uuid::now_v7().to_string();
    for (method, path, body, auth) in [
        (
            Method::PATCH,
            format!("/api/v1/namespaces/team/people/{random_id}"),
            Some(json!({"name":"Nobody"})),
            (Some(callers.alice), None),
        ),
        (
            Method::PATCH,
            carol_path,
            Some(json!({"name":"Carol"})),
            (Some(callers.bob), None),
        ),
        (
            Method::PATCH,
            bob_path.clone(),
            Some(json!({"role":"admin"})),
            (Some(callers.alice), Some(key_k)),
        ),
        (
            Method::DELETE,
            bob_path,
            None,
            (Some(callers.alice), Some(key_k5.as_str())),
        ),
    ] {
        let response = expect_problem(
            router,
            (method, &path),
            body,
            auth,
            (StatusCode::FORBIDDEN, "test.policy_refused"),
        )
        .await;
        assert_eq!(response["detail"], POLICY_REFUSED_DETAIL);
    }

    assert!(
        list_people_ids(router, callers.alice)
            .await
            .contains_key("bob")
    );
    expect_json(
        router,
        (Method::GET, "/api/v1/namespaces/team/people"),
        None,
        (Some(callers.bob), None),
        StatusCode::OK,
    )
    .await;
    policy.armed.store(false, Ordering::SeqCst);
    key_k5
}

async fn assert_knowledge_policy_isolation(
    router: &Router,
    alice: &str,
    space_slug: &str,
    policy: &TestCallerPolicy,
) -> String {
    let base = format!("/api/v1/namespaces/team/spaces/{space_slug}/knowledge");
    let created = expect_json(
        router,
        (Method::POST, &base),
        Some(json!({"path":"policy-guide","summary":"Initial","content":"Body"})),
        (Some(alice), None),
        StatusCode::CREATED,
    )
    .await;
    let key = created["key"].as_str().unwrap();
    let entry_path = format!("{base}/{key}");
    policy.deny_get_knowledge.store(true, Ordering::SeqCst);
    assert_knowledge_policy_isolation_probes(router, alice, &base, &entry_path).await;
    assert_suffix_input_isolation(router, alice, &base, policy).await;
    let missing_path = format!("{base}/missing-guide");
    let (existing_bad_body, _) = send_json(
        router,
        Method::PATCH,
        &entry_path,
        Some(Value::Null),
        (Some(alice), None),
    )
    .await;
    let (missing_bad_body, _) = send_json(
        router,
        Method::PATCH,
        &missing_path,
        Some(Value::Null),
        (Some(alice), None),
    )
    .await;
    assert_ne!(existing_bad_body, StatusCode::NOT_FOUND);
    assert_eq!(missing_bad_body, existing_bad_body);
    expect_json(
        router,
        (Method::PATCH, &entry_path),
        Some(json!({"version":1,"summary":"Updated"})),
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    policy.deny_get_knowledge.store(false, Ordering::SeqCst);
    created["id"].as_str().unwrap().to_owned()
}

async fn assert_pin_visibility(
    fixture: &Fixture,
    users_file: &Path,
    (space, entry): (&str, &str),
    policy: &Arc<TestCallerPolicy>,
) {
    let mut config = fixture.config.clone();
    config.users_file = Some(users_file.to_path_buf());
    configure(&mut config);
    let (serving, (public, internal, _)) =
        serve(users_file_builder(config).caller_policy(policy.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let base = format!("/v1/namespaces/team/spaces/{space}");
    let agent = pin_file_agent((public, internal), &alice, &base).await;
    let tasks = format!("/api{base}/tasks");
    let task = json_call(
        public,
        ("POST", &tasks),
        &agent,
        json!({"title":"Pin source files"}),
        201,
    )
    .await;
    let upload = format!("{tasks}/{}/upload", task["task_id"].as_str().unwrap());
    let pins = format!("{base}/pins");
    json_call(
        internal,
        ("POST", &pins),
        &alice,
        json!({"target":entry}),
        201,
    )
    .await;
    for (name, key) in [("first.txt", "F-1"), ("second.txt", "F-2")] {
        let file = json_call(
            public,
            ("POST", &upload),
            &agent,
            json!({"name":name,"size":1,"description":"Source","content":"x","encoding":"utf-8"}),
            201,
        )
        .await;
        assert_eq!(file["key"], key);
        json_call(
            internal,
            ("POST", &pins),
            &alice,
            json!({"target":key}),
            201,
        )
        .await;
    }
    assert_visible_pin_order(internal, &alice, &pins, entry, policy).await;
    serving.abort();
    let _ = serving.await;
}

async fn pin_file_agent(
    (public, internal): (SocketAddr, SocketAddr),
    alice: &str,
    base: &str,
) -> String {
    let prompt = json_call(
        internal,
        ("GET", &format!("{base}/join-prompt?tool=other")),
        alice,
        Value::Null,
        200,
    )
    .await;
    let agent = oauth_agent_connection((public, internal), alice, &prompt, "File source").await;
    join_space_agent(
        public,
        &agent,
        prompt["space"]["id"].as_str().unwrap(),
        ("File source", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    agent
}

async fn assert_visible_pin_order(
    internal: SocketAddr,
    alice: &str,
    pins: &str,
    entry: &str,
    policy: &TestCallerPolicy,
) {
    let first_page = format!("{pins}?limit=1");
    policy.deny_get_knowledge.store(true, Ordering::SeqCst);
    let first = json_call(internal, ("GET", &first_page), alice, Value::Null, 200).await;
    assert_eq!(first["count"], 2);
    assert_eq!(first["items"][0]["target"]["key"], "F-1");
    assert_eq!(first["items"][0]["place"], 1);
    let cursor = first["next_cursor"].as_str().unwrap();
    let next = format!("{first_page}&cursor={cursor}");
    let second = json_call(internal, ("GET", &next), alice, Value::Null, 200).await;
    assert_eq!(second["count"], 2);
    assert_eq!(second["items"][0]["target"]["key"], "F-2");
    assert_eq!(second["items"][0]["place"], 2);
    assert_eq!(second["next_cursor"], Value::Null);
    let file = first["items"][0]["target"]["id"].as_str().unwrap();
    let refused = json_call(
        internal,
        ("POST", &format!("{pins}/{file}/move")),
        alice,
        json!({"place":3}),
        422,
    )
    .await;
    assert_eq!(refused["code"], "pin.place_out_of_range");
    assert!(refused["detail"].as_str().unwrap().contains("has 2 pins"));

    policy.deny_get_knowledge.store(false, Ordering::SeqCst);
    json_call(
        internal,
        ("POST", &format!("{pins}/{entry}/move")),
        alice,
        json!({"place":3}),
        200,
    )
    .await;
    policy.deny_get_knowledge.store(true, Ordering::SeqCst);
    let after = json_call(internal, ("GET", &first_page), alice, Value::Null, 200).await;
    assert_eq!(after["next_cursor"], cursor);
    policy.deny_get_knowledge.store(false, Ordering::SeqCst);
}

async fn assert_knowledge_policy_isolation_probes(
    router: &Router,
    alice: &str,
    base: &str,
    entry_path: &str,
) {
    for path in [entry_path, &format!("{base}/missing-guide")] {
        expect_problem(
            router,
            (Method::GET, path),
            None,
            (Some(alice), None),
            (StatusCode::FORBIDDEN, "test.policy_refused"),
        )
        .await;
        expect_problem(
            router,
            (Method::PUT, path),
            None,
            (Some(alice), None),
            (
                StatusCode::METHOD_NOT_ALLOWED,
                "validation.method_not_allowed",
            ),
        )
        .await;
    }
    for path in [
        format!("{entry_path}/history"),
        format!("{base}/policy-guide/history"),
    ] {
        expect_json(
            router,
            (Method::GET, &path),
            None,
            (Some(alice), None),
            StatusCode::OK,
        )
        .await;
    }
    expect_problem(
        router,
        (Method::GET, &format!("{base}/missing-guide/history")),
        None,
        (Some(alice), None),
        (StatusCode::FORBIDDEN, "test.policy_refused"),
    )
    .await;
    let mut versions = Vec::new();
    for suffix in ["?r=1", "?%72=1"] {
        versions.push(
            expect_json(
                router,
                (Method::GET, &format!("{entry_path}{suffix}")),
                None,
                (Some(alice), None),
                StatusCode::OK,
            )
            .await,
        );
    }
    assert_eq!(versions[1], versions[0]);
}

async fn assert_suffix_input_isolation(
    router: &Router,
    alice: &str,
    base: &str,
    policy: &TestCallerPolicy,
) {
    policy.deny_get_knowledge.store(false, Ordering::SeqCst);
    expect_json(
        router,
        (Method::POST, base),
        Some(json!({"path":"suffix-guide/history","summary":"Initial","content":"Body"})),
        (Some(alice), None),
        StatusCode::CREATED,
    )
    .await;
    policy.deny_get_knowledge.store(true, Ordering::SeqCst);
    for path in [
        format!("{base}/suffix-guide/history"),
        format!("{base}/missing-guide/history"),
    ] {
        expect_problem(
            router,
            (Method::PATCH, &path),
            Some(Value::Null),
            (Some(alice), None),
            (StatusCode::BAD_REQUEST, "validation.malformed"),
        )
        .await;
        expect_problem(
            router,
            (Method::DELETE, &path),
            None,
            (Some(alice), None),
            (StatusCode::BAD_REQUEST, "validation.malformed"),
        )
        .await;
    }
}

async fn assert_removals(
    router: &Router,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
    space_slug: &str,
    key_k5: &str,
) {
    let bob_path = format!("/api/v1/namespaces/team/people/{}", ids["bob"]);
    let members_path = format!("/api/v1/namespaces/team/spaces/{space_slug}/members");
    expect_json(
        router,
        (Method::POST, &members_path),
        Some(json!({"person":"bob","role":"viewer"})),
        (Some(callers.alice), None),
        StatusCode::CREATED,
    )
    .await;

    let handoffs = assert_departure_preview(router, callers, ids, &bob_path, key_k5).await;

    let key_k6 = Uuid::now_v7().to_string();
    for key in [key_k5, key_k5, key_k6.as_str()] {
        let body = expect_json(
            router,
            (Method::DELETE, &bob_path),
            Some(json!({"confirm":true})),
            (Some(callers.alice), Some(key)),
            StatusCode::OK,
        )
        .await;
        assert_eq!(body, json!({"outcome": "done"}));
    }
    assert!(
        !list_people_ids(router, callers.alice)
            .await
            .contains_key("bob")
    );
    expect_problem(
        router,
        (Method::DELETE, &bob_path),
        None,
        (Some(callers.alice), Some(key_k5)),
        (StatusCode::UNPROCESSABLE_ENTITY, "idempotency.key_reused"),
    )
    .await;
    for ((_, path), (bearer, person)) in handoffs.into_iter().zip([
        (callers.alice, Some(ids["alice"].as_str())),
        (callers.alice, None),
        (callers.carol, Some(ids["carol"].as_str())),
    ]) {
        let request = read_departure_request(router, &path, bearer).await;
        assert_eq!(request["status"], "pending");
        assert_eq!(request["waits_on"]["id"].as_str(), person);
        if person.is_none() {
            assert_eq!(request.get("waits_on"), Some(&Value::Null));
        }
    }
    assert_bob_cleaned_up(router, callers.alice, callers.bob, &members_path).await;
    expect_problem(
        router,
        (Method::PATCH, &bob_path),
        Some(json!({"name":"Bob"})),
        (Some(callers.alice), None),
        (StatusCode::NOT_FOUND, "not_found.generic"),
    )
    .await;
}

async fn assert_departure_preview(
    router: &Router,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
    bob_path: &str,
    key: &str,
) -> [(String, String); 3] {
    let handoff = departure_handoff(router, callers, "Handoff", (true, "alice")).await;
    let unassigned = departure_handoff(router, callers, "Unassigned", (true, "")).await;
    let hidden = departure_handoff(router, callers, "Private notes", (false, "carol")).await;
    for body in [json!([true]), json!({"confirm":"true"})] {
        let rejected = expect_problem(
            router,
            (Method::DELETE, bob_path),
            Some(body),
            (Some(callers.alice), Some(key)),
            (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
        )
        .await;
        assert!(rejected.get("preview").is_none());
    }
    let preview = expect_problem(
        router,
        (Method::DELETE, bob_path),
        Some(json!({})),
        (Some(callers.alice), Some(key)),
        (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    )
    .await;
    assert_eq!(
        preview["preview"],
        json!([
            "Bob Park loses access to Our organization now; their work stays as a former member's.",
            {"kind":"requests","space_id":handoff.0,"space_name":"Handoff","count":1,
                "recipient":{"id":ids["alice"],"username":"alice","name":"alice"}},
            {"kind":"requests","space_id":unassigned.0,"space_name":"Unassigned","count":1,"recipient":null},
            {"kind":"private_requests","count":1,"unassigned":0,"spaces":1},
            {"kind":"space_owners","space_id":handoff.0,"space_name":"Handoff",
                "owners":[{"id":ids["alice"],"username":"alice","name":"alice"}]},
            {"kind":"private_space_owners","spaces":1,"yours":0},
            {"kind":"credentials","cli_sign_ins":1},
        ])
    );
    assert_eq!(
        read_departure_request(router, &handoff.1, callers.alice).await["waits_on"]["id"],
        ids["bob"]
    );
    assert!(
        list_people_ids(router, callers.bob)
            .await
            .contains_key("bob")
    );

    [handoff, unassigned, hidden]
}

async fn departure_handoff(
    router: &Router,
    callers: &PeopleCallers<'_>,
    name: &str,
    (visible, successor): (bool, &str),
) -> (String, String) {
    let space = expect_json(
        router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":name,"visibility":if visible { "open" } else { "private" }})),
        (Some(callers.bob), None),
        StatusCode::CREATED,
    )
    .await;
    let base = format!(
        "/api/v1/namespaces/team/spaces/{}",
        space["slug"].as_str().unwrap()
    );
    for person in if visible {
        &["alice", "carol"][..]
    } else {
        &["carol"][..]
    } {
        expect_json(
            router,
            (Method::POST, &format!("{base}/members")),
            Some(json!({"person":person,"role":"contributor"})),
            (Some(callers.bob), None),
            StatusCode::CREATED,
        )
        .await;
    }
    let proposal = expect_json(router, (Method::POST, &format!("{base}/knowledge/propose")),
        Some(json!({"proposals":[{"action":"create","path":"Guide","summary":"Review","content":"Body"}]})),
        (Some(callers.carol), None), StatusCode::CREATED).await;
    let request = &proposal["requests"][0];
    assert_eq!(request["waits_on"]["name"], "Bob Park");
    if !successor.is_empty() {
        expect_json(
            router,
            (Method::PATCH, &format!("{base}/members/{successor}")),
            Some(json!({"role":"admin"})),
            (Some(callers.bob), None),
            StatusCode::OK,
        )
        .await;
    }
    (
        space["id"].as_str().unwrap().to_owned(),
        format!("{base}/requests/{}", request["id"].as_str().unwrap()),
    )
}

async fn read_departure_request(router: &Router, path: &str, bearer: &str) -> Value {
    expect_json(
        router,
        (Method::GET, path),
        None,
        (Some(bearer), None),
        StatusCode::OK,
    )
    .await
}

async fn assert_bob_cleaned_up(router: &Router, alice: &str, prior_bob: &str, members_path: &str) {
    let members = expect_json(
        router,
        (Method::GET, members_path),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    assert!(
        !members["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["person"]["username"] == "bob")
    );
    assert_eq!(
        send_json(
            router,
            Method::GET,
            "/api/v1/namespaces/team/people",
            None,
            (Some(prior_bob), None),
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

async fn assert_restored_cleanup_replay_and_stale_actor(
    fixture: &mut Fixture,
    users_file: &Path,
    policy: &Arc<TestCallerPolicy>,
    state: (&PeopleCallers<'_>, &BTreeMap<String, String>, &str, &str),
) {
    let (callers, ids, space_slug, key_k5) = state;
    fixture.config.users_file = Some(users_file.to_path_buf());
    let (users_router, database) =
        closable_server(users_file_builder(fixture.config.clone())).await;
    assert_eq!(list_people_ids(&users_router, callers.alice).await, *ids);
    let members_path = format!("/api/v1/namespaces/team/spaces/{space_slug}/members");
    assert_bob_cleaned_up(&users_router, callers.alice, callers.bob, &members_path).await;
    let fresh_bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    close_server(users_router, database).await;

    let (router, database) = rebuild_accounts_server(fixture, policy).await;
    let bob_path = format!("/api/v1/namespaces/team/people/{}", ids["bob"]);
    let replay = expect_json(
        &router,
        (Method::DELETE, &bob_path),
        Some(json!({"confirm":true})),
        (Some(callers.alice), Some(key_k5)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(replay, json!({"outcome": "done"}));
    assert!(
        list_people_ids(&router, callers.alice)
            .await
            .contains_key("bob")
    );
    expect_json(
        &router,
        (Method::GET, "/api/v1/namespaces/team/people"),
        None,
        (Some(&fresh_bob), None),
        StatusCode::OK,
    )
    .await;

    assert_stale_actor_refused(&router, callers, ids, &fresh_bob).await;
    assert_self_leave(&router, callers.alice, callers.carol, &ids["carol"]).await;
    close_server(router, database).await;
}

async fn assert_stale_actor_refused(
    router: &Router,
    callers: &PeopleCallers<'_>,
    ids: &BTreeMap<String, String>,
    fresh_bob: &str,
) {
    let bob_path = format!("/api/v1/namespaces/team/people/{}", ids["bob"]);
    let carol_path = format!("/api/v1/namespaces/team/people/{}", ids["carol"]);
    expect_json(
        router,
        (Method::PATCH, &bob_path),
        Some(json!({"role":"admin"})),
        (Some(callers.alice), None),
        StatusCode::OK,
    )
    .await;

    let key_bob_replay = Uuid::now_v7().to_string();
    let seeded = expect_json(
        router,
        (Method::PATCH, &carol_path),
        Some(json!({"name":"Carol Admin"})),
        (Some(fresh_bob), Some(&key_bob_replay)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(seeded["person"]["name"], "Carol Admin");
    assert_paused_patches_refused_after_removal(
        router,
        callers.alice,
        fresh_bob,
        (&bob_path, &carol_path),
        &key_bob_replay,
    )
    .await;
}

async fn assert_paused_patches_refused_after_removal(
    router: &Router,
    alice: &str,
    fresh_bob: &str,
    paths: (&str, &str),
    key_bob_replay: &str,
) {
    let (bob_path, carol_path) = paths;
    let (fresh_polled, fresh_release, fresh_task) = spawn_paused_patch(
        router,
        carol_path,
        fresh_bob,
        None,
        r#"{"name":"Carol Stale"}"#,
    );
    let (replay_polled, replay_release, replay_task) = spawn_paused_patch(
        router,
        carol_path,
        fresh_bob,
        Some(key_bob_replay),
        r#"{"name":"Carol Admin"}"#,
    );
    fresh_polled.await.unwrap();
    replay_polled.await.unwrap();

    let key_k7 = Uuid::now_v7().to_string();
    let removed = expect_json(
        router,
        (Method::DELETE, bob_path),
        Some(json!({"confirm":true})),
        (Some(alice), Some(&key_k7)),
        StatusCode::OK,
    )
    .await;
    assert_eq!(removed, json!({"outcome": "done"}));
    assert!(!list_people_ids(router, alice).await.contains_key("bob"));

    let _ = fresh_release.send(());
    let _ = replay_release.send(());
    for task in [fresh_task, replay_task] {
        let (status, body) = task.await.unwrap();
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(body["code"], "not_found.generic");
    }
    let (status, _) = send_json(
        router,
        Method::GET,
        "/api/v1/namespaces/team/people",
        None,
        (Some(fresh_bob), None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

async fn assert_self_leave(router: &Router, alice: &str, carol: &str, carol_id: &str) {
    let carol_path = format!("/api/v1/namespaces/team/people/{carol_id}");
    let preview = expect_problem(
        router,
        (Method::DELETE, &carol_path),
        None,
        (Some(carol), None),
        (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    )
    .await;
    assert_eq!(
        preview["preview"][0],
        "You lose access to Our organization now; your work stays as a former member's."
    );
    let left = expect_json(
        router,
        (Method::DELETE, &carol_path),
        Some(json!({"confirm":true})),
        (Some(carol), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(left, json!({"outcome": "done"}));
    assert_eq!(
        send_json(
            router,
            Method::GET,
            "/api/v1/namespaces/team/people",
            None,
            (Some(carol), None),
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let omitted = expect_json(
        router,
        (
            Method::GET,
            &format!("/api/v1/namespaces/team/people?person_id={carol_id}"),
        ),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(omitted["total"], 0);
    assert_eq!(omitted["items"], json!([]));
    assert_former_person_left(router, alice, carol_id).await;
}

async fn assert_former_person_left(router: &Router, alice: &str, carol_id: &str) {
    let former = expect_json(
        router,
        (
            Method::GET,
            &format!("/api/v1/namespaces/team/people?former=true&person_id={carol_id}"),
        ),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(former["total"], 1);
    assert_eq!(former["next_cursor"], Value::Null);
    let items = former["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], carol_id);
    assert_eq!(items[0]["username"], "carol");
    assert!(items[0]["removed_at"].as_str().is_some());
    assert_eq!(items[0]["left"], true);
}

struct FormerMarksCase<'a> {
    base: &'a str,
    feed_url: &'a str,
    task_key: &'a str,
    records: &'a [String; 6],
    bob_id: &'a str,
    alice_id: &'a str,
}

#[tokio::test]
async fn former_member_marks_appear_on_records_and_feed() {
    let mut fixture = Fixture::new().await;
    fixture.config.release.insert("comments".into(), true);
    let (router, database) = closable_server(signed_in_builder(&mut fixture)).await;
    let users_file = fixture.config.users_file.clone().unwrap();
    let alice_api = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let _bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let ids = list_people_ids(&router, &alice_api).await;
    promote_admin(&fixture, &ids["alice"]).await;
    close_server(router, database).await;

    let mut config = fixture.config.clone();
    config.users_file = Some(users_file);
    configure(&mut config);
    let (serving, (public, internal, _)) = serve(users_file_builder(config)).await;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let (base, slug, task_key, records) =
        seed_former_member_work((public.unwrap(), internal), (&alice, &bob)).await;
    let feed_url = format!("/v1/namespaces/team/feed?space={slug}");
    let case = FormerMarksCase {
        base: &base,
        feed_url: &feed_url,
        task_key: &task_key,
        records: &records,
        bob_id: &ids["bob"],
        alice_id: &ids["alice"],
    };
    wait_for_former_member_feed(internal, &alice, &case).await;
    serving.abort();
    let _ = serving.await;

    fixture.config.users_file = None;
    let (router, database) = closable_server(Server::builder(fixture.config.clone())).await;
    assert_former_marks_after_removal(&router, &alice_api, &case).await;
    close_server(router, database).await;
    fixture.close().await;
}

async fn seed_former_member_work(
    (public, internal): (SocketAddr, SocketAddr),
    (alice, bob): (&str, &str),
) -> (String, String, String, [String; 6]) {
    let space = json_call(
        internal,
        ("POST", "/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"Former marks"}),
        201,
    )
    .await;
    let slug = space["slug"].as_str().unwrap().to_owned();
    let base = format!("/v1/namespaces/team/spaces/{slug}");
    let members = format!("{base}/members");
    let role_body = json!({"person":"bob","role":"contributor"});
    json_call(internal, ("POST", &members), alice, role_body, 201).await;
    let promote = json!({"role":"admin"});
    json_call(
        internal,
        ("PATCH", &format!("{members}/bob")),
        alice,
        promote,
        200,
    )
    .await;
    let agent = pin_file_agent((public, internal), bob, &base).await;
    let task_url = format!("/api{base}/tasks");
    let task_body = json!({"title":"Former task"});
    let task = json_call(public, ("POST", &task_url), &agent, task_body, 201).await;
    let decided = approve_former_guide(internal, alice, bob, ("former-guide", &base)).await;
    let asked = approve_former_guide(internal, bob, alice, ("asked-guide", &base)).await;
    let task_key = task["key"].as_str().unwrap().to_owned();
    let [comments, goal, added, linked] =
        seed_former_member_records((public, internal), (alice, bob, &agent), (&base, &task_key))
            .await;
    let records = [comments, goal, asked, decided, added, linked];
    (base, slug, task_key, records)
}

/// Bob comments beside Alice, sets a goal and uploads a file, and Bob's agent records a link.
async fn seed_former_member_records(
    (public, internal): (SocketAddr, SocketAddr),
    (alice, bob, agent): (&str, &str, &str),
    (base, task_key): (&str, &str),
) -> [String; 4] {
    let goals = format!("{base}/goals");
    let goal = json!({"title":"Ship","outcome":"It ships","checks":[{"wording":"It works"}],"due":"2099-12-31"});
    let goal = json_call(internal, ("POST", &goals), bob, goal, 201).await;
    let upload = format!("{base}/tasks/{task_key}/upload");
    let plan = json!({"name":"plan.md","content":"Plan","encoding":"utf-8"});
    let added = json_call(internal, ("POST", &upload), bob, plan, 201).await;
    let added = format!("{base}/files/{}", added["key"].as_str().unwrap());
    let comments = format!("{added}/comments");
    for (person, body) in [(bob, "Mine"), (alice, "Hers")] {
        let comment = json!({"body":body});
        json_call(internal, ("POST", &comments), person, comment, 201).await;
    }
    let link = format!("/api{base}/tasks/{task_key}/link");
    let address = json!({"address":"https://example.com/notes"});
    let linked = json_call(public, ("POST", &link), agent, address, 201).await;
    [
        comments,
        format!("{goals}/{}", goal["key"].as_str().unwrap()),
        added,
        format!("{base}/files/{}", linked["key"].as_str().unwrap()),
    ]
}

async fn approve_former_guide(
    internal: SocketAddr,
    author: &str,
    approver: &str,
    (path, base): (&str, &str),
) -> String {
    let body =
        json!({"proposals":[{"action":"create","path":path,"summary":"Review","content":"Body"}]});
    let propose_url = format!("{base}/knowledge/propose");
    let proposed = json_call(internal, ("POST", &propose_url), author, body, 201).await;
    let proposal = &proposed["requests"][0]["proposals"][0];
    let approve = format!(
        "{base}/knowledge/proposals/{}/approve",
        proposal["id"].as_str().unwrap()
    );
    let hash = json!({"hash":proposal["hash"]});
    json_call(internal, ("POST", &approve), approver, hash, 200).await;
    let request = proposed["requests"][0]["id"].as_str().unwrap();
    format!("{base}/requests/{request}")
}

async fn wait_for_former_member_feed(
    internal: SocketAddr,
    alice: &str,
    case: &FormerMarksCase<'_>,
) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let feed = json_call(internal, ("GET", case.feed_url), alice, Value::Null, 200).await;
        let actors = feed_actors(&feed);
        let has_agent = actors
            .iter()
            .any(|a| a["kind"] == "agent" && a["sponsor"]["id"] == case.bob_id);
        let has_bob = actors
            .iter()
            .any(|a| a["kind"] == "person" && a["id"] == case.bob_id);
        let has_alice = actors
            .iter()
            .any(|a| a["kind"] == "person" && a["id"] == case.alice_id);
        if has_agent && has_bob && has_alice {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Feed: {feed}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

fn feed_actors(feed: &Value) -> Vec<&Value> {
    feed["items"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|card| card["lines"].as_array().into_iter().flatten())
        .filter_map(|line| line.get("actor").filter(|actor| !actor.is_null()))
        .collect()
}

async fn assert_former_marks_after_removal(
    router: &Router,
    alice: &str,
    case: &FormerMarksCase<'_>,
) {
    let remove = format!("/api/v1/namespaces/team/people/{}", case.bob_id);
    let confirm = Some(json!({"confirm":true}));
    expect_json(
        router,
        (Method::DELETE, &remove),
        confirm,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    let entry_url = format!("/api{}/knowledge/former-guide", case.base);
    let entry = expect_json(
        router,
        (Method::GET, &entry_url),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(entry["provenance"]["approved_by"]["id"], case.bob_id);
    assert_eq!(entry["provenance"]["approved_by"]["former"], true);
    assert_eq!(
        entry["provenance"]["written_by"]["person"]["id"],
        case.alice_id
    );
    assert!(
        entry["provenance"]["written_by"]["person"]
            .get("former")
            .is_none()
    );
    let task_url = format!("/api{}/tasks/{}", case.base, case.task_key);
    let task = expect_json(
        router,
        (Method::GET, &task_url),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(task["person_id"], case.bob_id);
    assert_eq!(task["person_former"], true);
    assert_former_record_marks(router, alice, case).await;
    assert_former_feed_actors(router, alice, case).await;
}

async fn assert_former_record_marks(router: &Router, alice: &str, case: &FormerMarksCase<'_>) {
    let mut read = Vec::new();
    for record in case.records {
        let url = format!("/api{record}");
        let request = (Method::GET, url.as_str());
        let auth = (Some(alice), None);
        read.push(expect_json(router, request, None, auth, StatusCode::OK).await);
    }
    let [comments, goal, asked, decided, added, linked] = read.try_into().unwrap();
    let comments = comments["items"].as_array().unwrap();
    assert_eq!(comments[0]["author"]["former"], true);
    assert!(comments[1]["author"].get("former").is_none());
    assert_eq!(goal["terms"]["made"]["by"]["former"], true);
    assert_eq!(asked["asker"]["former"], true);
    assert!(asked["resolution"]["by"].get("former").is_none());
    assert_eq!(decided["resolution"]["by"]["former"], true);
    assert_eq!(decided["proposals"][0]["decided_by_former"], true);
    assert_eq!(added["added_by"]["former"], true);
    assert_eq!(added["versions"][0]["author"]["former"], true);
    assert_eq!(linked["link"]["recorded_for_former"], true);
    assert_eq!(linked["agent_sponsor"]["former"], true);
}

async fn assert_former_feed_actors(router: &Router, alice: &str, case: &FormerMarksCase<'_>) {
    let url = format!("/api{}", case.feed_url);
    let feed = expect_json(
        router,
        (Method::GET, &url),
        None,
        (Some(alice), None),
        StatusCode::OK,
    )
    .await;
    let actors = feed_actors(&feed);
    let agent = actors
        .iter()
        .find(|a| a["kind"] == "agent" && a["sponsor"]["id"] == case.bob_id)
        .unwrap();
    assert_eq!(agent["sponsor"]["former"], true);
    assert!(agent.get("former").is_none());
    let bob_actor = actors
        .iter()
        .find(|a| a["kind"] == "person" && a["id"] == case.bob_id)
        .unwrap();
    assert_eq!(bob_actor["former"], true);
    let alice_actor = actors
        .iter()
        .find(|a| a["kind"] == "person" && a["id"] == case.alice_id)
        .unwrap();
    assert!(alice_actor.get("former").is_none());
}

#[tokio::test]
async fn write_held_past_the_bound_answers_timeout() {
    let mut fixture = Fixture::new().await;
    let router = signed_in_server(&mut fixture).await;
    let token = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let holder = options.connect_for_migrations().await.unwrap();
    let transaction = holder
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    if holder.get_database_backend() == DbBackend::Postgres {
        let orgs = tenants_without_creator(&transaction).await.unwrap();
        assert_eq!(orgs.len(), 1);
        transaction
            .query_all(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("space_tenant"))
                    .and_where(Expr::col(Alias::new("id")).eq(orgs[0].id.parse::<Uuid>().unwrap()))
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
    }
    let started = Instant::now();
    let (status, body) = timeout(Duration::from_secs(3), create_space(&router, &token))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "server.timeout");
    assert!(started.elapsed() < Duration::from_secs(3));
    transaction.rollback().await.unwrap();
    holder.close().await.unwrap();
    drop(router);
    fixture.close().await;
}

async fn signed_in_server(fixture: &mut Fixture) -> Router {
    signed_in_builder(fixture).build().await.unwrap()
}

fn signed_in_builder(fixture: &mut Fixture) -> ServerBuilder {
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol"],
    ));
    users_file_builder(fixture.config.clone())
}

async fn list_people_ids(router: &Router, token: &str) -> BTreeMap<String, String> {
    let (status, body) = send_json(
        router,
        Method::GET,
        "/api/v1/namespaces/team/people?limit=100",
        None,
        (Some(token), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["username"].as_str().unwrap().to_owned(),
                item["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

pub(crate) async fn promote_admin(fixture: &Fixture, person_id: &str) {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    database
        .execute(
            &Query::update()
                .table(Alias::new("account_person"))
                .value(Alias::new("role"), "admin")
                .and_where(
                    Expr::col(Alias::new("person_id")).eq(Uuid::parse_str(person_id).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

async fn personal_person_id(fixture: &Fixture, org_person_id: &str) -> String {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = options.connect_for_migrations().await.unwrap();
    let org_person = Uuid::parse_str(org_person_id).unwrap();
    let account_row = database
        .query_one(
            &Query::select()
                .column(Alias::new("account_id"))
                .from(Alias::new("account_person"))
                .and_where(Expr::col(Alias::new("person_id")).eq(org_person))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    let account_id: Uuid = account_row.try_get_by_index(0).unwrap();
    let personal_row = database
        .query_one(
            &Query::select()
                .column(Alias::new("person_id"))
                .from(Alias::new("account_person"))
                .and_where(Expr::col(Alias::new("account_id")).eq(account_id))
                .and_where(Expr::col(Alias::new("person_id")).ne(org_person))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    let personal_id: Uuid = personal_row.try_get_by_index(0).unwrap();
    database.close().await.unwrap();
    personal_id.to_string()
}

async fn expect_json(
    router: &Router,
    target: (Method, &str),
    body: Option<Value>,
    auth: (Option<&str>, Option<&str>),
    expected: StatusCode,
) -> Value {
    let (method, path) = target;
    let (status, response) = send_json(router, method, path, body, auth).await;
    assert_eq!(status, expected, "{path}: {response}");
    response
}

async fn expect_problem(
    router: &Router,
    target: (Method, &str),
    body: Option<Value>,
    auth: (Option<&str>, Option<&str>),
    expected: (StatusCode, &str),
) -> Value {
    let response = expect_json(router, target, body, auth, expected.0).await;
    assert_eq!(response["type"], "about:blank", "{response}");
    assert_eq!(response["status"], expected.0.as_u16(), "{response}");
    assert_eq!(response["code"], expected.1, "{response}");
    assert!(
        response["title"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{response}"
    );
    assert!(
        response["detail"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{response}"
    );
    assert!(response["exit_code"].is_u64(), "{response}");
    response
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TestWebApiState {
    library: LibraryState,
    caller_resolver: Arc<dyn CallerResolver>,
    file_streams: FileStreams,
    #[builder(default = Arc::new(UploadSlots::default()))]
    upload_slots: Arc<UploadSlots>,
}

impl fmt::Debug for TestWebApiState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestWebApiState")
            .field("library", &self.library)
            .field("file_streams", &self.file_streams)
            .field("upload_slots", &self.upload_slots)
            .finish_non_exhaustive()
    }
}

impl WebApiState for TestWebApiState {
    fn live_agent_tools(
        &self,
        _tenant_id: &str,
        _person_id: &str,
    ) -> BoxFuture<'_, anyhow::Result<Vec<String>>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn library(&self) -> &LibraryState {
        &self.library
    }

    fn caller_time_zone(&self, _person_id: &str) -> BoxFuture<'_, anyhow::Result<Option<String>>> {
        Box::pin(ready(Ok(None)))
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.caller_resolver.as_ref()
    }

    fn file_streams(&self) -> &FileStreams {
        &self.file_streams
    }

    fn upload_slots(&self) -> &UploadSlots {
        &self.upload_slots
    }

    fn issue_preview_grants<'a>(
        &'a self,
        _caller: &'a Caller,
        _namespace: &'a str,
        _items: &'a [GrantRequest],
        _client_hints: Option<&'a lorebay_web_api::ClientHints>,
    ) -> BoxFuture<'a, Result<Vec<IssueItem>, PreviewError>> {
        Box::pin(ready(Err(anyhow::anyhow!(
            "preview grants unused in writes test"
        )
        .into())))
    }

    fn renew_preview_grants<'a>(
        &'a self,
        _caller: &'a Caller,
        _namespace: &'a str,
        _tokens: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<RenewItem>, PreviewError>> {
        Box::pin(ready(Err(anyhow::anyhow!(
            "preview grants unused in writes test"
        )
        .into())))
    }

    fn open_preview_grant<'a>(
        &'a self,
        _token: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<OpenedGrant>>> {
        Box::pin(ready(Ok(None)))
    }

    fn open_tab_grant<'a>(
        &'a self,
        _token: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<lorebay_web_api::OpenedTab>>> {
        Box::pin(ready(Ok(None)))
    }

    fn renew_tab_grant<'a>(
        &'a self,
        _token: &'a str,
        _tab_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<chrono::DateTime<chrono::Utc>>, PreviewError>> {
        Box::pin(ready(Ok(None)))
    }
}

struct FailingCallerResolver;

impl CallerResolver for FailingCallerResolver {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        Box::pin(async { Err(anyhow::anyhow!("database unavailable")) })
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StaticCaller {
    caller: Caller,
}

impl CallerResolver for StaticCaller {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        let caller = self.caller.clone();
        Box::pin(async move { Ok(Some(caller)) })
    }
}

fn test_web_api_router(
    library: LibraryState,
    caller_resolver: Arc<dyn CallerResolver>,
    file_streams: FileStreams,
) -> Router {
    let state = TestWebApiState::builder()
        .library(library)
        .caller_resolver(caller_resolver)
        .file_streams(file_streams)
        .build();
    apply_problems(
        web_api_routes().with_state(state),
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Include)
            .host("test")
            .build(),
    )
}

#[tokio::test]
async fn web_api_internal_failures_return_sanitized_problems_without_committing() {
    let mut fixture = Fixture::new().await;
    let (router, database) = closable_server(signed_in_builder(&mut fixture)).await;
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let ids = list_people_ids(&router, &alice).await;
    promote_admin(&fixture, &ids["alice"]).await;
    let tenant = expect_json(
        &router,
        (Method::GET, "/api/v1/namespaces/team"),
        None,
        (Some(&alice), None),
        StatusCode::OK,
    )
    .await;
    close_server(router, database).await;

    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = Database::connect(&options).await.unwrap();
    let mut storage = fixture.config.storage.clone();
    storage.path = Some(fixture.config.data_directory.join("blobs"));
    let blobs = default_blob_store(&storage, &StorageSettings::default())
        .await
        .unwrap();
    let keys = Arc::new(LocalKeyFile::new(Some(
        fixture.config.data_directory.join("master.key"),
    )));
    let file_streams = FileStreams::new(
        blobs,
        ScopeKeys::new(
            database.clone(),
            keys,
            Arc::new(SystemClock),
            &StorageSettings::default(),
        ),
        Root::new(&fixture.config.storage.root).unwrap(),
    );
    let caller = Caller {
        sign_in_device: None,
        account_id: None,
        tenant_kind: TenantKind::Org,
        person_id: ids["alice"].clone(),
        person_sign_in_id: None,
        agent: None,
        agent_sign_in_id: None,
        agent_session_key: None,
        channel: None,
        org_role: Some(OrgRole::Admin),
        tenant_id: tenant["id"].as_str().unwrap().to_owned(),
    };
    assert_failing_caller_resolver(&fixture, &database, &file_streams).await;
    assert_rollback_leaves_no_space(&fixture, &database, &file_streams, &caller).await;
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn assert_failing_caller_resolver(
    fixture: &Fixture,
    database: &Database,
    file_streams: &FileStreams,
) {
    let library = observed_library(
        fixture,
        database,
        Records::default(),
        Commit::Save,
        Arc::new(FailingCallerResolver),
    )
    .await
    .unwrap();
    let caller_router = test_web_api_router(
        library.clone(),
        Arc::new(FailingCallerResolver),
        file_streams.clone(),
    );
    let caller_err = expect_problem(
        &caller_router,
        (Method::GET, "/namespaces/team/spaces"),
        None,
        (None, None),
        (StatusCode::INTERNAL_SERVER_ERROR, "server.internal"),
    )
    .await;
    assert_eq!(caller_err["exit_code"], 8);
    assert_eq!(
        caller_err["detail"],
        "Something went wrong on test. Try again."
    );
    assert_failing_mcp_caller_resolver(library, database, file_streams).await;
}

async fn assert_failing_mcp_caller_resolver(
    library: LibraryState,
    database: &Database,
    file_streams: &FileStreams,
) {
    let mut parts = Parts::default();
    let base = Url::parse("http://localhost/").unwrap();
    parts.insert(library);
    parts.insert(database.clone());
    parts.insert(file_streams.clone());
    parts.insert(Released::builder().surfaces([]).build());
    parts.insert(
        Bases::builder()
            .web(base.clone())
            .api(base.join("api/").unwrap())
            .mcp(base.join("mcp/").unwrap())
            .previews(None)
            .build(),
    );
    let mcp_state = lorebay_mcp::state(&parts).unwrap();
    let mcp_router = apply_problems(
        lorebay_mcp::transport_routes().with_state(mcp_state),
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Include)
            .host("test")
            .build(),
    );
    let response = mcp_router
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/team/00000000-0000-7000-8000-000000000001")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let mcp_err: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(mcp_err["code"], "server.internal");
    assert_eq!(mcp_err["exit_code"], 8);
    assert_eq!(
        mcp_err["detail"],
        "Something went wrong on test. Try again."
    );
}

async fn assert_rollback_leaves_no_space(
    fixture: &Fixture,
    database: &Database,
    file_streams: &FileStreams,
    caller: &Caller,
) {
    let rollback_router = test_web_api_router(
        rollback_library(fixture, database, Records::default())
            .await
            .unwrap(),
        Arc::new(StaticCaller::builder().caller(caller.clone()).build()),
        file_streams.clone(),
    );
    let write_err = expect_problem(
        &rollback_router,
        (Method::POST, "/namespaces/team/spaces"),
        Some(json!({"name": "Rolled back"})),
        (None, None),
        (StatusCode::INTERNAL_SERVER_ERROR, "server.internal"),
    )
    .await;
    assert_eq!(write_err["exit_code"], 8);
    assert_eq!(
        write_err["detail"],
        "Something went wrong on test. Try again."
    );

    let read_router = test_web_api_router(
        observed_library(
            fixture,
            database,
            Records::default(),
            Commit::Save,
            Arc::new(StaticCaller::builder().caller(caller.clone()).build()),
        )
        .await
        .unwrap(),
        Arc::new(StaticCaller::builder().caller(caller.clone()).build()),
        file_streams.clone(),
    );
    let spaces = expect_json(
        &read_router,
        (Method::GET, "/namespaces/team/spaces"),
        None,
        (None, None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(spaces["items"], json!([]));
}

fn spawn_paused_patch(
    router: &Router,
    path: &str,
    token: &str,
    key: Option<&str>,
    body: &str,
) -> (
    oneshot::Receiver<()>,
    oneshot::Sender<()>,
    JoinHandle<(StatusCode, Value)>,
) {
    let (polled_tx, polled_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let (head, tail) = body.split_at(body.len() / 2);
    let head = head.to_owned();
    let tail = tail.to_owned();
    let stream = stream::once(async move {
        let _ = polled_tx.send(());
        Ok::<_, Infallible>(Bytes::from(head))
    })
    .chain(stream::once(async move {
        let _ = release_rx.await;
        Ok::<_, Infallible>(Bytes::from(tail))
    }));
    let mut builder = Request::builder()
        .method(Method::PATCH)
        .uri(path)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    let request = builder.body(Body::from_stream(stream)).unwrap();
    let router = router.clone();
    let task = tokio::spawn(async move {
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    });
    (polled_rx, release_tx, task)
}

async fn send_json(
    router: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
    auth: (Option<&str>, Option<&str>),
) -> (StatusCode, Value) {
    let payload = body.map(|value| value.to_string());
    let content_type = payload.as_ref().map(|_| "application/json");
    send_request(
        router,
        method,
        path,
        (content_type, payload.as_deref()),
        auth,
    )
    .await
}

async fn send_request(
    router: &Router,
    method: Method,
    path: &str,
    body: (Option<&str>, Option<&str>),
    auth: (Option<&str>, Option<&str>),
) -> (StatusCode, Value) {
    let (content_type, raw_body) = body;
    let (token, idempotency_key) = auth;
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)));
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    if let Some(content_type) = content_type {
        builder = builder.header("content-type", content_type);
    }
    let payload = raw_body.map_or_else(Body::empty, |raw| Body::from(raw.to_owned()));
    // A task of its own: a debug write doesn't fit in the stack under this file's large test futures.
    let response = tokio::spawn(router.clone().oneshot(builder.body(payload).unwrap()))
        .await
        .unwrap()
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn create_space(router: &Router, token: &str) -> (StatusCode, Value) {
    request(
        router,
        "/api/v1/namespaces/team/spaces",
        json!({"name":"Bounded team"}),
        Some(token),
    )
    .await
}

async fn request(
    router: &Router,
    path: &str,
    body: Value,
    token: Option<&str>,
) -> (StatusCode, Value) {
    send_json(router, Method::POST, path, Some(body), (token, None)).await
}

use std::mem::take;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use lorebay_core::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy, Refusal, RefusalKind,
    SpaceRole, WriteOperation,
};
use lorebay_database::DatabaseOptions;
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::audit_events::support::{add_space_member, connect_agent};
use crate::discovery::{MemberCall, MemberCalls, ShownLimits};
use crate::helpers::{
    ConfigurableReadPolicy, Fixture, browser_session, json_call, network_cli_credentials,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, request, request_headers, serve};
use crate::writes::promote_admin;

const WEB_BASE: &str = "https://lorebay.test:8443/web";
const SPACES: &str = "/v1/namespaces/team/spaces";
const ADMIN: &[&str] = &[
    "read_tenant",
    "manage_tenant",
    "manage_members",
    "manage_agents",
    "read_audit_log",
    "export_org",
    "read_content",
    "write_content",
];
const NARROWED: &[&str] = &["read_tenant", "read_content", "test.review"];

struct RecordingNamespacePolicy {
    inner: ConfigurableReadPolicy,
    calls: Mutex<Vec<(CallOperation, String)>>,
    member_calls: Option<Arc<MemberCalls>>,
}

impl CallerPolicy for RecordingNamespacePolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        self.inner.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        self.calls
            .lock()
            .unwrap()
            .push((call.operation, format!("{:?}", call.target)));
        if call.operation == CallOperation::Write(WriteOperation::AddMember)
            && let Some(recorder) = &self.member_calls
        {
            let (CallTarget::Space(reference), Some(space)) = (call.target, call.space) else {
                return Box::pin(async {
                    anyhow::bail!("AddMember policy needs the original target and verified space")
                });
            };
            let entry = MemberCall::Policy {
                reference: reference.to_owned(),
                space: space.id.clone(),
                name: space.name.clone(),
            };
            recorder
                .calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(entry);
            if recorder.deny.load(Ordering::SeqCst) {
                return Box::pin(async {
                    Ok(Allowance::Refused(
                        Refusal::builder()
                            .kind(RefusalKind::Rule)
                            .code("test.member_refused")
                            .sentence("The host refused this addition.")
                            .build(),
                    ))
                });
            }
        }
        self.inner.allow(transaction, call)
    }
}

fn namespace_policy() -> RecordingNamespacePolicy {
    let inner = ConfigurableReadPolicy::new(
        "get_namespace",
        "test.namespace_refused",
        "This namespace read is refused.",
        NARROWED.to_vec(),
    )
    .with_refusal(
        "list_agents",
        "test.agents_list_refused",
        "This agent list read is refused.",
    )
    .with_refusal(
        "list_tasks",
        "test.tasks_list_refused",
        "This task list read is refused.",
    );
    RecordingNamespacePolicy {
        inner,
        calls: Mutex::new(Vec::new()),
        member_calls: None,
    }
}

#[tokio::test]
async fn add_member_asks_host_only_after_space_and_role_checks() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol", "dave", "erin"],
    ));
    let recorder = Arc::new(MemberCalls::default());
    let policy = RecordingNamespacePolicy {
        member_calls: Some(recorder.clone()),
        ..namespace_policy()
    };
    let (serving, (_, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .caller_policy(Arc::new(policy))
            .entitlements(Arc::new(ShownLimits {
                member_calls: Some(recorder.clone()),
                ..ShownLimits::default()
            })),
    )
    .await;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let carol = browser_session(internal, "carol").await;
    let dave = browser_session(internal, "dave").await;
    let owner = get(internal, "/v1/namespaces/team", &alice).await;
    promote_admin(&fixture, owner["person_id"].as_str().unwrap()).await;
    create_team_spaces(internal, &alice).await;
    let path = format!("{SPACES}/team");
    let renamed = json!({"slug":"main-room"});
    let team = json_call(internal, ("PATCH", &path), &alice, renamed, 200).await;
    let space = team["id"].as_str().unwrap();
    let other = get(internal, &format!("{SPACES}/at-capacity"), &alice).await;
    *recorder.replacement.lock().unwrap() =
        Some(Uuid::parse_str(other["id"].as_str().unwrap()).unwrap());
    let database = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap())
        .unwrap()
        .connect_for_migrations()
        .await
        .unwrap();
    check_member_prechecks(
        internal,
        &database,
        &recorder,
        (&alice, &bob, &carol, &dave),
        (owner["id"].as_str().unwrap(), space),
    )
    .await;
    check_member_retries(internal, &database, &recorder, &alice, space).await;
    database.close().await.unwrap();
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn post_member(
    internal: SocketAddr,
    (token, space): (&str, &str),
    (person, role): (&str, &str),
    key: Option<Uuid>,
) -> String {
    let mut headers =
        format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
    if let Some(key) = key {
        headers.push_str(&format!("Idempotency-Key: {key}\r\n"));
    }
    request_headers(
        internal,
        "POST",
        &format!("{SPACES}/{space}/members"),
        &json!({"person": person, "role": role}).to_string(),
        &headers,
    )
    .await
}

async fn check_member_prechecks(
    internal: SocketAddr,
    db: &impl ConnectionTrait,
    recorder: &MemberCalls,
    (owner, admin, contributor, outsider): (&str, &str, &str, &str),
    (tenant, team): (&str, &str),
) {
    prepare_restricted_spaces(internal, db, owner, tenant).await;
    for (person, role) in [("bob", "admin"), ("carol", "contributor")] {
        let answer = post_member(internal, (owner, "team"), (person, role), None).await;
        assert!(answer.starts_with("HTTP/1.1 201"), "{answer}");
    }
    recorder.calls.lock().unwrap().clear();
    for (caller, space, role, status, code) in [
        (outsider, "team", "viewer", 404, "not_found.generic"),
        (owner, "saved-room", "viewer", 409, "space.archived"),
        (owner, "review-room", "viewer", 409, "space.held"),
        (
            contributor,
            "team",
            "viewer",
            403,
            "access.role_not_allowed",
        ),
        (admin, "team", "owner", 403, "access.role_not_allowed"),
    ] {
        for key in [None, Some(Uuid::now_v7())] {
            let answer = post_member(internal, (caller, space), ("dave", role), key).await;
            assert!(
                answer.starts_with(&format!("HTTP/1.1 {status}")),
                "{answer}"
            );
            assert_eq!(body(&answer)["code"], code);
        }
    }
    assert!(
        recorder.calls.lock().unwrap().is_empty(),
        "ineligible targets never reach the host"
    );
    for (deny, code) in [
        (true, "test.member_refused"),
        (false, "member.not_in_tenant"),
    ] {
        recorder.deny.store(deny, Ordering::SeqCst);
        let answer = post_member(
            internal,
            (owner, "team"),
            ("missing-person", "viewer"),
            None,
        )
        .await;
        assert_eq!(body(&answer)["code"], code);
        assert_eq!(
            take(&mut *recorder.calls.lock().unwrap()),
            [member_policy_call(team)]
        );
    }
}

async fn prepare_restricted_spaces(
    internal: SocketAddr,
    db: &impl ConnectionTrait,
    owner: &str,
    tenant: &str,
) {
    let create = async |name| {
        json_call(
            internal,
            ("POST", SPACES),
            owner,
            json!({"name": name}),
            201,
        )
        .await
    };
    create("Saved room").await;
    let archive = format!("{SPACES}/saved-room/archive");
    json_call(
        internal,
        ("POST", &archive),
        owner,
        json!({"confirm":true}),
        200,
    )
    .await;
    let space = create("Review room").await;
    let id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    let now = chrono::Utc::now();
    db.execute(
        &Query::insert()
            .into_table(Alias::new("space_hold"))
            .columns(
                [
                    "id",
                    "tenant_id",
                    "space_id",
                    "reason",
                    "sentence",
                    "set_at",
                    "started_at",
                    "db_started_at",
                    "created_at",
                    "updated_at",
                ]
                .map(Alias::new),
            )
            .values_panic([
                Uuid::now_v7().into(),
                Uuid::parse_str(tenant).unwrap().into(),
                id.into(),
                "review_required".into(),
                "Review in progress.".into(),
                now.into(),
                now.into(),
                now.into(),
                now.into(),
                now.into(),
            ])
            .to_owned(),
    )
    .await
    .unwrap();
}

fn member_policy_call(space: &str) -> MemberCall {
    MemberCall::Policy {
        reference: "team".into(),
        space: space.to_owned(),
        name: "Team".into(),
    }
}

async fn check_member_retries(
    internal: SocketAddr,
    db: &DatabaseConnection,
    recorder: &MemberCalls,
    owner: &str,
    space: &str,
) {
    let people = get(internal, "/v1/namespaces/team/people", owner).await;
    for (key, username) in [(None, "dave"), (Some(Uuid::now_v7()), "erin")] {
        let person = people["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|person| person["username"] == username)
            .unwrap()["id"]
            .as_str()
            .unwrap();
        let before = member_events_and_role(db, person, space).await;
        for (stale_attempts, attempts, status) in [(3, 3, 503), (1, 2, 201)] {
            recorder
                .stale_attempts
                .store(stale_attempts, Ordering::SeqCst);
            let answer = post_member(internal, (owner, "team"), (username, "viewer"), key).await;
            assert!(
                answer.starts_with(&format!("HTTP/1.1 {status}")),
                "{answer}"
            );
            let calls = take(&mut *recorder.calls.lock().unwrap());
            let allow = MemberCall::Allow(space.to_owned(), person.to_owned());
            let expected = [member_policy_call(space), allow];
            assert_eq!(calls.len(), attempts * expected.len());
            assert!(
                calls
                    .chunks_exact(expected.len())
                    .all(|pair| pair == expected)
            );
            let (events, role) = member_events_and_role(db, person, space).await;
            if status == 503 {
                assert_eq!(body(&answer)["code"], "server.timeout");
                assert!(
                    answer
                        .to_ascii_lowercase()
                        .contains("\r\nretry-after: 1\r\n")
                );
                assert_eq!(
                    (events, role),
                    before,
                    "all stale attempts roll back together"
                );
            } else {
                assert_eq!((events, role), (before.0 + 1, Some(SpaceRole::Viewer)));
            }
        }
    }
}

async fn member_events_and_role(
    db: &DatabaseConnection,
    person: &str,
    space: &str,
) -> (usize, Option<SpaceRole>) {
    use sea_orm::sea_query::{Expr, ExprTrait};
    let tx = db.begin().await.unwrap();
    let rows = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("event"))
        .and_where(Expr::col(Alias::new("kind")).eq("member.added"))
        .to_owned();
    let count = tx.query_all(&rows).await.unwrap().len();
    let role = lorebay_core::read_role(&tx, person, space).await.unwrap();
    tx.commit().await.unwrap();
    (count, role)
}

#[tokio::test]
async fn namespace_read_returns_host_permissions_and_canonical_address() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol"],
    ));
    fixture.config.bases.web = Some(WEB_BASE.into());
    fixture.config.bases.api = Some("https://lorebay.test:8443/api".into());
    fixture.config.bases.mcp = Some("https://lorebay.test:8443/mcp".into());
    let policy = Arc::new(namespace_policy());
    let (serving, (public, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .caller_policy(policy.clone())
            .entitlements(Arc::new(ShownLimits {
                private_space_limit: Some(1),
                ..ShownLimits::default()
            })),
    )
    .await;
    let public = public.unwrap();
    let token = sign_in(&fixture, public, internal).await;
    let people = get(internal, "/v1/namespaces/team/people", &token).await;
    let alice = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap();
    promote_admin(&fixture, alice["id"].as_str().unwrap()).await;
    let answer = get(internal, "/v1/namespaces/team", &token).await;
    assert_namespace(&answer, "team", ADMIN);
    assert_eq!(answer["person_id"], alice["id"]);
    create_team_spaces(internal, &token).await;
    assert_private_limit_access((public, internal), &token, &policy).await;
    assert_openapi(internal).await;
    policy
        .inner
        .override_permissions
        .store(true, Ordering::SeqCst);
    let narrowed = get(internal, "/v1/namespaces/team", &token).await;
    assert_namespace(&narrowed, "team", NARROWED);
    for key in ["id", "slug", "name", "kind", "address", "role", "person_id"] {
        assert_eq!(answer[key], narrowed[key]);
    }
    assert_unknown_namespaces(internal, &token).await;
    assert_agents_list_policy(internal, &policy, &token).await;
    serving.abort();
    let _ = serving.await;
    assert_renamed_slug(&fixture, policy, &token, &answer).await;
    fixture.close().await;
}

async fn assert_agents_list_policy(
    internal: SocketAddr,
    policy: &RecordingNamespacePolicy,
    token: &str,
) {
    policy.inner.refuse_reads.store(true, Ordering::SeqCst);
    let refusal = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(refusal.starts_with("HTTP/1.1 403"), "{refusal}");
    assert_eq!(body(&refusal)["code"], "test.namespace_refused");
    assert_eq!(body(&refusal)["detail"], "This namespace read is refused.");
    let list_refusal = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team/agents?all=true",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(list_refusal.starts_with("HTTP/1.1 403"), "{list_refusal}");
    assert_eq!(body(&list_refusal)["code"], "test.agents_list_refused");
    assert_eq!(
        body(&list_refusal)["detail"],
        "This agent list read is refused."
    );
    assert_namespace_tasks_policy(internal, policy, token).await;
    let role_refusal = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team/agents?all=true",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(role_refusal.starts_with("HTTP/1.1 403"), "{role_refusal}");
    assert_eq!(body(&role_refusal)["code"], "access.role_not_allowed");
    assert_agent_prompt_sweep(internal, token).await;
}

async fn assert_namespace_tasks_policy(
    internal: SocketAddr,
    policy: &RecordingNamespacePolicy,
    token: &str,
) {
    policy.calls.lock().unwrap().clear();
    let tasks = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team/tasks",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(tasks.starts_with("HTTP/1.1 403"), "{tasks}");
    assert_eq!(body(&tasks)["code"], "test.tasks_list_refused");
    assert_eq!(body(&tasks)["detail"], "This task list read is refused.");
    assert_eq!(
        policy
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(operation, _)| *operation == CallOperation::Read("list_tasks"))
            .cloned()
            .collect::<Vec<_>>(),
        vec![(
            CallOperation::Read("list_tasks"),
            format!("{:?}", CallTarget::None)
        )]
    );
    policy.inner.refuse_reads.store(false, Ordering::SeqCst);
    assert_eq!(
        get(internal, "/v1/namespaces/team/tasks", token).await["items"],
        json!([])
    );
}

async fn assert_agent_prompt_sweep(internal: SocketAddr, token: &str) {
    let prompt_in_tenant = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team/agents/unknown/prompt",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(
        prompt_in_tenant.starts_with("HTTP/1.1 422"),
        "{prompt_in_tenant}"
    );
    assert_eq!(body(&prompt_in_tenant)["code"], "validation.failed");
    let prompt_foreign = request_headers(
        internal,
        "GET",
        "/v1/namespaces/unknown/agents/unknown/prompt",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(
        prompt_foreign.starts_with("HTTP/1.1 404"),
        "{prompt_foreign}"
    );
    assert_eq!(body(&prompt_foreign)["code"], "not_found.generic");
}

async fn assert_unknown_namespaces(internal: SocketAddr, token: &str) {
    for slug in ["unknown", "bob"] {
        let response = request_headers(
            internal,
            "GET",
            &format!("/v1/namespaces/{slug}"),
            "",
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 404"), "{response}");
        assert_eq!(body(&response)["code"], "not_found.generic");
    }
}

async fn sign_in(fixture: &Fixture, public: SocketAddr, internal: SocketAddr) -> String {
    network_cli_credentials(
        public,
        internal,
        fixture.config.bases.api.as_deref().unwrap(),
    )
    .await["access_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn get(address: SocketAddr, path: &str, token: &str) -> Value {
    let response = request_headers(
        address,
        "GET",
        path,
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    body(&response)
}

fn body(response: &str) -> Value {
    serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}

fn assert_namespace(answer: &Value, slug: &str, expected: &[&str]) {
    assert!(Uuid::parse_str(answer["id"].as_str().unwrap()).is_ok());
    assert_eq!(answer["slug"], slug);
    assert_eq!(answer["name"], "Team");
    assert_eq!(answer["kind"], "org");
    assert_eq!(answer["address"], format!("{WEB_BASE}/{slug}"));
    assert_eq!(answer["role"], "admin");
    let mut actual: Vec<_> = answer["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

async fn assert_renamed_slug(
    fixture: &Fixture,
    policy: Arc<RecordingNamespacePolicy>,
    token: &str,
    original: &Value,
) {
    let mut config = fixture.config.clone();
    config.org.slug = Some("acme".into());
    policy.inner.refuse_reads.store(false, Ordering::SeqCst);
    let (serving, (_, internal, _)) = serve(users_file_builder(config).caller_policy(policy)).await;
    let prior = request_headers(
        internal,
        "GET",
        "/v1/namespaces/team",
        "",
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert!(prior.starts_with("HTTP/1.1 404"), "{prior}");
    let current = get(internal, "/v1/namespaces/acme", token).await;
    assert_namespace(&current, "acme", NARROWED);
    assert_eq!(current["id"], original["id"]);
    let spaces = get(internal, "/v1/namespaces/acme/spaces", token).await;
    assert_eq!(
        spaces["items"][0]["namespace"],
        json!({"id": original["id"], "slug": "acme"})
    );
    serving.abort();
    let _ = serving.await;
}

async fn create_team_spaces(internal: SocketAddr, token: &str) {
    for (name, visibility) in [("Team", "open"), ("At capacity", "private")] {
        let body = json!({"name":name,"visibility":visibility});
        json_call(internal, ("POST", SPACES), token, body, 201).await;
    }
}

async fn assert_private_limit_access(
    (public, internal): (SocketAddr, SocketAddr),
    owner: &str,
    policy: &RecordingNamespacePolicy,
) {
    add_space_member(public, owner, "team", "bob", "contributor").await;
    let agent = connect_agent((public, internal), "alice", "team", "Planner").await;
    let outsider = browser_session(internal, "carol").await;
    let contributor = browser_session(internal, "bob").await;
    let change =
        async |(listener, prefix): (SocketAddr, &str), slug: &str, caller: &str, status| {
            let path = format!("{prefix}{SPACES}/{slug}");
            let body = json!({"visibility":"private"});
            json_call(listener, ("PATCH", &path), caller, body, status).await
        };
    let people = (internal, "");
    let missing = change(people, "missing", &outsider, 404).await;
    assert_eq!(missing["code"], "not_found.generic");
    assert_eq!(change(people, "team", &outsider, 404).await, missing);
    for (entry, caller, status, code) in [
        (people, contributor.as_str(), 403, "access.role_not_allowed"),
        ((public, "/api"), agent.as_str(), 403, "caller.person_only"),
        (people, owner, 402, "space.capacity"),
    ] {
        assert_eq!(change(entry, "team", caller, status).await["code"], code);
    }
    assert_no_agent_member_policy_call(public, &agent, policy).await;
}

async fn assert_no_agent_member_policy_call(
    public: SocketAddr,
    agent: &str,
    policy: &RecordingNamespacePolicy,
) {
    policy.calls.lock().unwrap().clear();
    for (method, tail, body) in [
        ("POST", "members", json!({"person":"bob"})),
        ("PATCH", "members/bob", json!({"role":"viewer"})),
        (
            "PATCH",
            "members/Planner",
            json!({"role":"viewer","sponsor":"alice"}),
        ),
        ("DELETE", "members/bob", json!({"confirm":true})),
    ] {
        let path = format!("/api{SPACES}/at-capacity/{tail}");
        for keyed in [false, true] {
            let mut headers =
                format!("Authorization: Bearer {agent}\r\nContent-Type: application/json\r\n");
            if keyed {
                headers.push_str(&format!("Idempotency-Key: {}\r\n", Uuid::now_v7()));
            }
            let response =
                request_headers(public, method, &path, &body.to_string(), &headers).await;
            assert!(response.starts_with("HTTP/1.1 403"), "{response}");
            assert_eq!(self::body(&response)["code"], "caller.person_only");
        }
    }
    assert!(policy.calls.lock().unwrap().iter().all(|(operation, _)| {
        !matches!(
            operation,
            CallOperation::Write(
                WriteOperation::AddMember
                    | WriteOperation::ChangeMember
                    | WriteOperation::RemoveMember
            )
        )
    }));
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_openapi(address: SocketAddr) {
    let response = request(address, "GET", "/openapi.json", "").await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let document = body(&response);
    for path in [
        "/v1/namespaces/{namespace}/spaces",
        "/v1/me/username/accept",
        "/v1/me/device-requests/{user_code}",
        "/v1/namespaces/{namespace}/agents/{agent}/decline",
        "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
    ] {
        let responses = &document["paths"][path]["post"]["responses"];
        assert!(
            responses["503"]["headers"]["Retry-After"].is_object(),
            "{path}: {responses}"
        );
        let invalid = responses["422"]["description"].as_str().unwrap();
        assert!(
            invalid.contains("idempotency.key_reused"),
            "{path}: {responses}"
        );
        assert!(
            invalid.contains("idempotency.key_expired"),
            "{path}: {responses}"
        );
        assert!(
            responses["503"]["description"]
                .as_str()
                .unwrap()
                .contains("idempotency.in_progress"),
            "{path}: {responses}"
        );
    }
    assert!(
        !document["info"]["description"]
            .as_str()
            .unwrap()
            .contains("Replay protection depends on the operation")
    );
    let reference = unwrap_delivery_ref(
        &document["paths"]["/v1/namespaces/{namespace}"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"],
    );
    let schema = document
        .pointer(reference.strip_prefix('#').unwrap())
        .unwrap();
    let required = schema["required"].as_array().unwrap();
    for field in [
        "id",
        "slug",
        "name",
        "kind",
        "address",
        "role",
        "permissions",
        "person_id",
    ] {
        assert!(required.contains(&json!(field)), "{field}: {schema}");
    }
    assert_eq!(schema["properties"]["address"]["type"], "string");
    assert_eq!(schema["properties"]["permissions"]["type"], "array");
    assert_eq!(
        schema["properties"]["permissions"]["items"]["type"],
        "string"
    );
    assert_eq!(schema["properties"]["person_id"]["type"], "string");
    let role = &schema["properties"]["role"];
    assert!(role.to_string().contains("null"), "{role}");
    assert!(
        role.to_string()
            .contains("#/components/schemas/NamespaceRole"),
        "{role}"
    );
    assert_eq!(
        document["components"]["schemas"]["NamespaceRole"]["enum"],
        json!(["admin", "member"])
    );
    assert_server_openapi(&document);
    assert_list_openapi(&document);
    assert_device_openapi(&document);
    assert_join_prompt_openapi(&document);
    assert_audit_events_openapi(&document);
    assert_spaces_openapi(&document);
    assert_agents_list_openapi(&document);
    assert_agent_detail_and_prompt_openapi(&document);
    let public_response = request(address, "GET", "/v1/openapi.json", "").await;
    assert!(
        public_response.starts_with("HTTP/1.1 200"),
        "{public_response}"
    );
    for document in [&document, &body(&public_response)] {
        assert_goal_write_openapi(document);
        assert_write_outcome_openapi(document);
        assert_cli_step_openapi(document);
        assert_eq!(
            document["paths"]["/v1/namespaces/{namespace}/tasks"]["get"]["operationId"],
            "list_namespace_tasks"
        );
    }
    assert_spaces_openapi(&body(&public_response));
}

fn assert_goal_write_openapi(document: &Value) {
    let mut invalid = Vec::new();
    for (suffix, method) in [
        ("", "patch"),
        ("/gates", "patch"),
        ("/drop", "post"),
        ("/reopen", "post"),
    ] {
        let path = format!("/v1/namespaces/{{namespace}}/spaces/{{space}}/goals/{{goal}}{suffix}");
        let operation = &document["paths"][&path][method];
        let responses = &operation["responses"];
        let parameters = operation["parameters"].as_array().unwrap();
        if !parameters
            .iter()
            .any(|p| p["name"] == "Idempotency-Key" && p["in"] == "header")
        {
            invalid.push(format!("{path}: missing Idempotency-Key header"));
        }
        for code in ["idempotency.key_reused", "idempotency.key_expired"] {
            if !responses["422"]["description"]
                .as_str()
                .is_some_and(|s| s.contains(code))
                || responses["409"]["description"]
                    .as_str()
                    .unwrap()
                    .contains(code)
            {
                invalid.push(format!(
                    "{path}: {code} must be documented under 422, not 409"
                ));
            }
        }
        for (status, response) in responses.as_object().unwrap() {
            if status != "200" && !response["content"]["application/problem+json"].is_object() {
                invalid.push(format!(
                    "{path}: {status} must use application/problem+json"
                ));
            }
        }
    }
    invalid.extend(goal_request_schema_problems(document));
    assert!(invalid.is_empty(), "{}", invalid.join("\n"));
}

fn goal_request_schema_problems(document: &Value) -> Vec<String> {
    let mut invalid = Vec::new();
    for (suffix, method, names) in [
        (
            "/{goal}",
            "patch",
            &["title", "outcome", "due", "cadence"][..],
        ),
        ("", "post", &["title", "outcome", "due"][..]),
    ] {
        let path = format!("/v1/namespaces/{{namespace}}/spaces/{{space}}/goals{suffix}");
        let reference = document["paths"][&path][method]["requestBody"]["content"]
            ["application/json"]["schema"]["$ref"].as_str().unwrap();
        let fields = &document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap()["properties"];
        for field in names {
            if fields[field]["type"] != "string" {
                invalid.push(format!(
                    "{path}: {field} must be a non-nullable string: {}",
                    fields[field]
                ));
            }
        }
    }
    invalid
}

fn assert_agent_write_limit_openapi(document: &Value) {
    for id in [
        "create_task",
        "change_task",
        "claim_task",
        "add_checkpoint",
        "finish_task",
        "cancel_task",
        "propose_knowledge",
        "revise_request",
        "withdraw_request",
        "withdraw_namespace_request",
        "upload_file",
        "join_space",
    ] {
        let operation = document["paths"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|path| path.as_object().unwrap().values())
            .find(|operation| operation["operationId"] == id)
            .unwrap_or_else(|| panic!("missing operation {id}"));
        let response = &operation["responses"]["429"];
        assert_eq!(
            response["description"], "agent.too_many_writes",
            "{operation}"
        );
        assert!(response["headers"]["Retry-After"].is_object(), "{response}");
    }
}

fn assert_spaces_openapi(document: &Value) {
    assert_agent_write_limit_openapi(document);
    let list_op = &document["paths"]["/v1/namespaces/{namespace}/spaces"]["get"];
    let q_param = list_op["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|parameter| parameter["name"] == "q" && parameter["in"] == "query")
        .unwrap_or_else(|| panic!("missing q parameter: {list_op}"));
    assert_eq!(q_param["required"], false, "{q_param}");
    assert!(
        !q_param["description"].as_str().unwrap_or("").is_empty(),
        "{q_param}"
    );
    assert_eq!(q_param["schema"]["type"], "string", "{q_param}");
    assert_eq!(q_param["schema"]["minLength"], 1, "{q_param}");
    assert_eq!(q_param["schema"]["maxLength"], 200, "{q_param}");
    assert_eq!(
        list_op["responses"]["422"]["description"],
        "validation.failed"
    );
    let schemas = &document["components"]["schemas"];
    let space = &schemas["SpaceResponse"];
    let required = space["required"].as_array().unwrap();
    for field in [
        "id",
        "slug",
        "namespace",
        "name",
        "about",
        "settings",
        "visibility",
        "role",
        "caller_person",
        "agent_ok",
        "agent_role",
        "counts",
        "created_at",
    ] {
        assert!(required.contains(&json!(field)), "{field}: {space}");
    }
    assert_eq!(
        space["properties"]["namespace"]["$ref"],
        "#/components/schemas/SpaceNamespaceResponse"
    );
    assert!(
        space["properties"]["about"].to_string().contains("null"),
        "{space}"
    );
    assert_eq!(
        space["properties"]["counts"]["$ref"],
        "#/components/schemas/SpaceCountsResponse"
    );
    assert_eq!(
        resolve_schema(document, &space["properties"]["created_at"])["format"],
        "date-time"
    );
    assert_space_nested_openapi(schemas);
}

fn assert_space_nested_openapi(schemas: &Value) {
    assert_eq!(
        schemas["SpaceVisibility"]["enum"],
        json!(["open", "private"])
    );
    assert_eq!(
        schemas["SpaceSettingsResponse"]["required"],
        json!(["joining_role", "agent_ok", "agent_role"])
    );
    let roles = schemas["AddMemberRequest"]["required"].as_array().unwrap();
    assert_eq!(roles, &[json!("person")]);
    assert_eq!(
        schemas["AddMemberRequest"]["properties"]["role"]["type"],
        "string"
    );
    assert_eq!(
        schemas["SpaceMembersResponse"]["properties"]["visibility"],
        schemas["SpaceResponse"]["properties"]["visibility"]
    );
    let namespace = &schemas["SpaceNamespaceResponse"];
    for field in ["id", "slug"] {
        assert_eq!(namespace["properties"][field]["type"], "string");
        assert!(
            namespace["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
    let counts = &schemas["SpaceCountsResponse"];
    for field in ["people", "agents", "tasks", "knowledge", "files"] {
        assert_eq!(counts["properties"][field]["type"], "integer");
        assert_eq!(counts["properties"][field]["minimum"], 0);
        assert!(
            counts["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
    assert_eq!(
        counts["properties"]["by_role"]["$ref"],
        "#/components/schemas/SpaceRoleCountsResponse"
    );
    assert!(
        counts["required"]
            .as_array()
            .unwrap()
            .contains(&json!("by_role"))
    );
    let by_role = &schemas["SpaceRoleCountsResponse"];
    for field in ["owner", "admin", "contributor", "viewer"] {
        assert_eq!(by_role["properties"][field]["type"], "integer");
        assert_eq!(by_role["properties"][field]["minimum"], 0);
        assert!(
            by_role["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
}

fn assert_agents_list_openapi(document: &Value) {
    let operation = &document["paths"]["/v1/namespaces/{namespace}/agents"]["get"];
    let parameters = operation["parameters"].as_array().unwrap();
    for name in [
        "namespace",
        "limit",
        "cursor",
        "all",
        "sponsor",
        "status",
        "connection",
        "vendor",
        "space",
        "q",
        "sort",
    ] {
        assert!(
            parameters.iter().any(|parameter| parameter["name"] == name),
            "missing parameter {name}: {parameters:?}"
        );
    }
    for array_param in ["status", "connection", "vendor", "space"] {
        let param = parameters
            .iter()
            .find(|parameter| parameter["name"] == array_param)
            .unwrap();
        assert_ne!(
            param.get("required").and_then(Value::as_bool),
            Some(true),
            "{param}"
        );
        assert_eq!(param["style"], "form", "{param}");
        assert_eq!(param["explode"], true, "{param}");
        let schema = resolve_schema(document, &param["schema"]);
        assert_eq!(schema["type"], "array", "{param}");
        let items = resolve_schema(document, &schema["items"]);
        assert_eq!(items["type"], "string", "{items}");
        if matches!(array_param, "status" | "connection") {
            assert!(items["enum"].is_array(), "{items}");
        }
    }
    let sort_param = parameters
        .iter()
        .find(|parameter| parameter["name"] == "sort")
        .unwrap();
    assert_ne!(
        sort_param.get("required").and_then(Value::as_bool),
        Some(true),
        "{sort_param}"
    );
    let sort_schema = resolve_schema(document, &sort_param["schema"]);
    assert_eq!(sort_schema["enum"], json!(["attention", "name"]));
    assert_eq!(
        operation["responses"]["403"]["description"],
        "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule"
    );
    assert_eq!(
        operation["responses"]["422"]["description"],
        "validation.failed"
    );
    assert_agents_list_schemas(document, operation);
}

fn assert_agents_list_schemas(document: &Value, operation: &Value) {
    let page = resolve_delivery_schema(
        document,
        &operation["responses"]["200"]["content"]["application/json"]["schema"],
    );
    for field in ["items", "next_cursor"] {
        assert!(page["required"].as_array().unwrap().contains(&json!(field)));
    }
    assert!(page["properties"]["counts"].is_object());
    assert!(page["properties"]["total"].is_object());
    let item = resolve_schema(document, &page["properties"]["items"]["items"]);
    for field in [
        "id",
        "name",
        "state",
        "status",
        "connection",
        "spaces",
        "private_spaces",
        "current_task",
        "last_task_at",
        "joined_at",
        "awaiting_first_space",
        "sponsor",
        "vendor",
        "sign_ins",
    ] {
        assert!(
            item["required"].as_array().unwrap().contains(&json!(field)),
            "missing required {field}: {item}"
        );
    }
    for conditional in ["sponsor_name", "last_used_at"] {
        assert!(item["properties"][conditional].is_object());
        assert!(
            !item["required"]
                .as_array()
                .unwrap()
                .contains(&json!(conditional))
        );
    }
    let space_schema = resolve_schema(document, &item["properties"]["spaces"]["items"]);
    let role_schema = resolve_schema(document, &space_schema["properties"]["role"]);
    assert_eq!(role_schema["enum"], json!(["contributor", "viewer"]));
    let vendor_schema = resolve_schema(document, &item["properties"]["vendor"]);
    assert_eq!(vendor_schema["properties"]["strength"]["type"], "string");
    assert!(
        !vendor_schema["required"]
            .as_array()
            .unwrap()
            .contains(&json!("strength"))
    );
}

fn assert_agent_detail_and_prompt_openapi(document: &Value) {
    assert_agent_detail_openapi(document);
    assert_agent_prompt_openapi(document);
}

fn assert_agent_detail_openapi(document: &Value) {
    let detail = &document["paths"]["/v1/namespaces/{namespace}/agents/{agent}"]["get"];
    let params = detail["parameters"].as_array().unwrap();
    assert!(
        params
            .iter()
            .any(|param| param["name"] == "sponsor" && param["in"] == "query")
    );
    let d401 = detail["responses"]["401"]["description"].as_str().unwrap();
    assert!(d401.contains("agent_sign_in.ended"), "401: {d401}");
    let d403 = detail["responses"]["403"]["description"].as_str().unwrap();
    for code in [
        "access.role_not_allowed",
        "agent.disconnected",
        "agent.no_space",
        "caller.person_only",
    ] {
        assert!(d403.contains(code), "detail 403 missing {code}: {d403}");
    }
    for status in ["401", "402", "403", "404", "422", "500", "501", "503"] {
        assert!(detail["responses"][status].is_object(), "detail {status}");
    }
    let detail_schema = resolve_delivery_schema(
        document,
        &detail["responses"]["200"]["content"]["application/json"]["schema"],
    );
    assert!(detail_schema.pointer("/properties/notice").is_none());
    assert!(detail_schema["allOf"].as_array().is_none_or(|parts| {
        parts
            .iter()
            .all(|part| resolve_schema(document, part)["properties"]["notice"].is_null())
    }));
    let agent_schema = &document["components"]["schemas"]["Agent"];
    assert!(agent_schema["properties"]["notice"].is_null());
    let waiting_prop = detail_schema
        .pointer("/properties/waiting")
        .or_else(|| {
            detail_schema["allOf"].as_array().and_then(|parts| {
                parts
                    .iter()
                    .find_map(|p| p.get("properties")?.get("waiting"))
            })
        })
        .expect("AgentDetail.waiting");
    let waiting_item = resolve_schema(document, &waiting_prop["items"]);
    for field in ["id", "key", "kind", "short_link"] {
        assert!(
            waiting_item["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field)),
            "waiting missing {field}: {waiting_item}"
        );
    }
    assert!(
        waiting_item["properties"]["short_link"]
            .to_string()
            .contains("null")
    );
}

fn assert_agent_prompt_openapi(document: &Value) {
    let prompt = &document["paths"]["/v1/namespaces/{namespace}/agents/{agent}/prompt"]["get"];
    let params = prompt["parameters"].as_array().unwrap();
    let kind_param = params.iter().find(|p| p["name"] == "kind").unwrap();
    assert_eq!(kind_param["required"], true);
    let kind_schema = resolve_schema(document, &kind_param["schema"]);
    assert_eq!(
        kind_schema["enum"],
        json!(["follow_up", "rename", "retry", "stop"])
    );
    for (optional, kind_word) in [("task", "retry"), ("name", "rename")] {
        let param = params.iter().find(|p| p["name"] == optional).unwrap();
        assert_ne!(param.get("required").and_then(Value::as_bool), Some(true));
        let desc = param["description"].as_str().unwrap_or_default();
        assert!(
            desc.contains(kind_word) && desc.contains("ignored"),
            "prompt param {optional} description: {desc}"
        );
    }
    let p401 = prompt["responses"]["401"]["description"].as_str().unwrap();
    assert!(p401.contains("agent_sign_in.ended"), "401: {p401}");
    let p403 = prompt["responses"]["403"]["description"].as_str().unwrap();
    for code in ["agent.disconnected", "agent.no_space", "caller.person_only"] {
        assert!(p403.contains(code), "prompt 403 missing {code}: {p403}");
    }
    for status in ["401", "402", "403", "404", "422", "500", "501", "503"] {
        assert!(prompt["responses"][status].is_object(), "prompt {status}");
    }
    let prompt_schema = resolve_delivery_schema(
        document,
        &prompt["responses"]["200"]["content"]["application/json"]["schema"],
    );
    for field in ["kind", "prompt"] {
        assert!(
            prompt_schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
}

fn assert_audit_events_openapi(document: &Value) {
    let operation = &document["paths"]["/v1/namespaces/{namespace}/audit-events"]["get"];
    assert_eq!(operation["operationId"], "list_audit_events");
    let params = operation["parameters"].as_array().unwrap();
    for name in [
        "namespace",
        "limit",
        "cursor",
        "person",
        "kind",
        "actor",
        "from",
        "to",
    ] {
        assert!(
            params.iter().any(|parameter| parameter["name"] == name),
            "missing parameter {name}: {operation}"
        );
    }
    for (name, field) in [
        ("Lorebay-Hidden-Events", "hidden.events"),
        ("Lorebay-Hidden-Private-Spaces", "hidden.private_spaces"),
    ] {
        let header = &operation["responses"]["200"]["headers"][name];
        assert_eq!(header["schema"]["type"], "integer");
        assert_eq!(header["schema"]["minimum"], 0);
        assert!(header["description"].as_str().unwrap().contains(field));
    }
    let page_ref = unwrap_delivery_ref(
        &operation["responses"]["200"]["content"]["application/json"]["schema"],
    );
    let page = document
        .pointer(page_ref.strip_prefix('#').unwrap())
        .unwrap();
    let page_required = page["required"].as_array().unwrap();
    assert!(page_required.contains(&json!("items")));
    assert!(page_required.contains(&json!("next_cursor")));
    assert!(!page_required.contains(&json!("hidden")));
    assert!(
        operation["responses"]["200"]["content"]
            .get("text/csv")
            .is_some()
    );
    let responses = &operation["responses"];
    for status in [
        "400", "401", "402", "403", "404", "405", "422", "500", "501", "503",
    ] {
        assert_eq!(
            responses[status]["content"]["application/problem+json"]["schema"]["$ref"],
            "#/components/schemas/ProblemDocument",
            "audit-events status {status}: {operation}"
        );
    }
    assert!(
        responses["401"]["description"]
            .as_str()
            .unwrap()
            .contains("agent_sign_in.ended"),
        "audit-events 401 description: {}",
        responses["401"]["description"]
    );
}

fn assert_join_prompt_openapi(document: &Value) {
    let operation =
        &document["paths"]["/v1/namespaces/{namespace}/spaces/{space}/join-prompt"]["get"];
    assert!(
        operation["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|parameter| parameter["name"] == "tool" && parameter["in"] == "query")
    );
    assert_eq!(
        operation["responses"]["422"]["description"],
        "validation.failed"
    );
}

fn assert_device_openapi(document: &Value) {
    let schemas = &document["components"]["schemas"];
    let decision = &schemas["DeviceDecisionRequest"];
    assert_eq!(decision["properties"]["namespace"]["type"], "string");
    assert!(
        !decision["required"]
            .as_array()
            .unwrap()
            .contains(&json!("namespace"))
    );
    assert_eq!(
        schemas["DeviceResponse"]["properties"]["namespaces"]["items"]["$ref"],
        "#/components/schemas/DeviceNamespaceResponse"
    );
    for field in ["id", "slug", "name"] {
        assert_eq!(
            schemas["DeviceNamespaceResponse"]["properties"][field]["type"],
            "string"
        );
        assert!(
            schemas["DeviceNamespaceResponse"]["required"]
                .as_array()
                .unwrap()
                .contains(&json!(field))
        );
    }
}

fn assert_server_openapi(document: &Value) {
    for path in ["/v1/discovery", "/v1/openapi.json"] {
        assert!(document["paths"][path]["get"].is_object());
    }
    assert_problem_openapi(document);
}

fn assert_problem_openapi(document: &Value) {
    let responses = &document["paths"]["/v1/namespaces/{namespace}"]["get"]["responses"];
    for status in ["401", "404", "500", "503"] {
        assert_eq!(
            responses[status]["content"]["application/problem+json"]["schema"]["$ref"],
            "#/components/schemas/ProblemDocument",
            "status {status}"
        );
    }
    let problem = &document["components"]["schemas"]["ProblemDocument"];
    let problem_required = problem["required"].as_array().unwrap();
    for field in ["type", "title", "status", "code", "detail"] {
        assert!(
            problem_required.contains(&json!(field)),
            "{field}: {problem}"
        );
    }
    assert_eq!(
        problem["properties"]["errors"]["items"]["$ref"],
        "#/components/schemas/InvalidFieldDocument"
    );
    let field_doc = &document["components"]["schemas"]["InvalidFieldDocument"];
    let field_required = field_doc["required"].as_array().unwrap();
    for field in ["field", "code", "detail"] {
        assert!(
            field_required.contains(&json!(field)),
            "{field}: {field_doc}"
        );
    }
}

fn assert_list_openapi(document: &Value) {
    let page_ref = unwrap_delivery_ref(
        &document["paths"]["/v1/namespaces"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"],
    );
    let page = document
        .pointer(page_ref.strip_prefix('#').unwrap())
        .unwrap();
    let page_required = page["required"].as_array().unwrap();
    assert!(page_required.contains(&json!("items")), "{page}");
    assert!(page_required.contains(&json!("next_cursor")), "{page}");
    assert!(
        page["properties"]["next_cursor"]
            .to_string()
            .contains("null"),
        "{page}"
    );
    let item = resolve_schema(document, &page["properties"]["items"]["items"]);
    let required = item["required"].as_array().unwrap();
    for field in ["id", "slug", "name", "kind", "role", "joined_at", "waiting"] {
        assert!(required.contains(&json!(field)), "{field}: {item}");
    }
    assert_eq!(
        item["properties"]["kind"]["enum"],
        json!(["org", "personal"])
    );
    assert_eq!(
        resolve_schema(document, &item["properties"]["joined_at"])["format"],
        "date-time"
    );
    assert_eq!(item["properties"]["waiting"]["type"], "integer");
    assert_eq!(item["properties"]["waiting"]["minimum"], 0);
    let role = &item["properties"]["role"];
    assert!(role.to_string().contains("null"), "{role}");
    assert!(
        role.to_string()
            .contains("#/components/schemas/NamespaceListRole"),
        "{role}"
    );
    assert_eq!(
        document["components"]["schemas"]["NamespaceListRole"]["enum"],
        json!(["admin", "member"])
    );
    assert_people_openapi(document);
}

fn assert_people_openapi(document: &Value) {
    let people_op = &document["paths"]["/v1/namespaces/{namespace}/people"]["get"];
    let params = people_op["parameters"].as_array().unwrap();
    let param = |name: &str| {
        params
            .iter()
            .find(|param| param["name"] == name)
            .unwrap_or_else(|| panic!("missing param {name}: {params:?}"))
    };
    for name in [
        "namespace",
        "limit",
        "cursor",
        "former",
        "find",
        "role",
        "person_id",
        "sort",
    ] {
        let p = param(name);
        if name == "namespace" {
            assert_eq!(p["in"], "path");
        } else {
            assert_eq!(p["in"], "query", "{p}");
        }
    }
    assert!(
        people_op["responses"]["401"]["description"]
            .as_str()
            .unwrap()
            .contains("agent_sign_in.ended")
    );
    assert_eq!(
        people_op["responses"]["403"]["description"],
        "agent.disconnected; agent.no_space; caller.person_only; space.sponsor_removed; a refusal's own code, for a rule"
    );
    assert_people_query_schemas(document, &param);
    assert_people_response_schema(document, people_op);
}

fn unwrap_delivery_ref(schema: &Value) -> &str {
    let wrapper = schema["allOf"].as_array().unwrap();
    let delivery_properties = wrapper[1]["properties"].as_object().unwrap();
    assert!(delivery_properties.contains_key("session_start"));
    assert!(delivery_properties.contains_key("space_context"));
    wrapper[0]["$ref"].as_str().unwrap()
}

fn resolve_delivery_schema<'a>(document: &'a Value, schema: &'a Value) -> &'a Value {
    let wrapper = schema["allOf"].as_array().unwrap();
    let delivery_properties = wrapper[1]["properties"].as_object().unwrap();
    assert!(delivery_properties.contains_key("session_start"));
    assert!(delivery_properties.contains_key("space_context"));
    resolve_schema(document, &wrapper[0])
}

fn assert_people_response_schema(document: &Value, people_op: &Value) {
    let people_page_ref = unwrap_delivery_ref(
        &people_op["responses"]["200"]["content"]["application/json"]["schema"],
    );
    let people_page = document
        .pointer(people_page_ref.strip_prefix('#').unwrap())
        .unwrap();
    let people_page_req = people_page["required"].as_array().unwrap();
    for field in ["items", "total", "next_cursor"] {
        assert!(
            people_page_req.contains(&json!(field)),
            "{field}: {people_page}"
        );
    }
    assert_eq!(people_page["properties"]["total"]["type"], "integer");
    let person_item = resolve_schema(document, &people_page["properties"]["items"]["items"]);
    let person_req = person_item["required"].as_array().unwrap();
    for field in [
        "id",
        "username",
        "name",
        "role",
        "added_at",
        "removed_at",
        "left",
        "agents",
        "photo",
    ] {
        assert!(person_req.contains(&json!(field)), "{field}: {person_item}");
    }
    assert_eq!(
        resolve_schema(document, &person_item["properties"]["added_at"])["format"],
        "date-time"
    );
    assert_eq!(person_item["properties"]["agents"]["type"], "integer");
    assert!(
        person_item["properties"]["photo"]
            .to_string()
            .contains("null"),
        "{person_item}"
    );
}

fn assert_people_query_schemas<'a>(document: &'a Value, param: &impl Fn(&str) -> &'a Value) {
    let former = param("former");
    assert_ne!(former["required"], json!(true));
    assert_eq!(
        resolve_schema(document, &former["schema"])["type"],
        "boolean"
    );
    let find = param("find");
    assert_eq!(resolve_schema(document, &find["schema"])["type"], "string");
    let role = param("role");
    assert_eq!(
        resolve_schema(document, &role["schema"])["enum"],
        json!(["admin", "member"])
    );
    let sort = param("sort");
    assert_eq!(
        resolve_schema(document, &sort["schema"])["enum"],
        json!(["name", "role"])
    );
    let person_id = param("person_id");
    assert_ne!(person_id["required"], json!(true));
    let style = person_id["style"].as_str().unwrap_or("form");
    assert_eq!(style, "form");
    assert_ne!(person_id["explode"], json!(false));
    let pid_schema = resolve_schema(document, &person_id["schema"]);
    assert_eq!(pid_schema["type"], "array", "{pid_schema}");
    assert_eq!(pid_schema["minItems"], 1, "{pid_schema}");
    assert_eq!(pid_schema["maxItems"], 100, "{pid_schema}");
    let item_schema = resolve_schema(document, &pid_schema["items"]);
    assert_eq!(item_schema["type"], "string", "{item_schema}");
    assert_eq!(item_schema["format"], "uuid", "{item_schema}");
}

fn resolve_schema<'a>(document: &'a Value, schema: &'a Value) -> &'a Value {
    match schema["$ref"].as_str() {
        Some(reference) => document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap(),
        None => schema,
    }
}

fn schema_requires(document: &Value, schema: &Value, field: &str) -> bool {
    let schema = resolve_schema(document, schema);
    let required = schema["required"]
        .as_array()
        .is_some_and(|required| required.contains(&json!(field)))
        || schema["allOf"].as_array().is_some_and(|parts| {
            parts
                .iter()
                .any(|part| schema_requires(document, part, field))
        });
    required
        || ["anyOf", "oneOf"].into_iter().any(|kind| {
            schema[kind].as_array().is_some_and(|parts| {
                !parts.is_empty()
                    && parts
                        .iter()
                        .all(|part| schema_requires(document, part, field))
            })
        })
}

fn assert_write_outcome_openapi(document: &Value) {
    let schemas = &document["components"]["schemas"];
    let member = &schemas["SpaceMembersResponse"]["properties"]["items"]["items"];
    assert!(schemas["SpaceMembersResponse"]["properties"]["counts"].is_object());
    assert!(schemas["SpaceMembersResponse"]["properties"]["next_cursor"].is_object());
    assert!(member.is_object());
    assert!(!schema_requires(document, member, "outcome"));
    if let Some(schema) = schemas.get("AdmissionResponse") {
        assert!(!schema_requires(document, schema, "outcome"));
    }
    assert!(document["paths"]["/v1/sign-in"]["delete"].is_object());
    assert_eq!(
        document["components"]["schemas"]["WriteOutcome"]["enum"],
        json!(["done", "partly_done", "waiting"])
    );
    for (path, operations) in document["paths"].as_object().unwrap() {
        if !path.starts_with("/v1/") {
            continue;
        }
        for (method, operation) in operations.as_object().unwrap() {
            if !["post", "patch", "put", "delete"].contains(&method.as_str()) {
                continue;
            }
            let expects_outcome = !matches!(
                path.as_str(),
                "/v1/namespaces/{namespace}/sign-ins/current/renewal-token"
                    | "/v1/namespaces/{namespace}/sign-ins/current/claim-renewals"
                    | "/v1/me/cli-steps"
            );
            for (status, response) in operation["responses"].as_object().unwrap() {
                if !status.starts_with('2') {
                    continue;
                }
                assert_ne!(status, "204", "{method} {path}");
                let schema = &response["content"]["application/json"]["schema"];
                assert_eq!(
                    schema_requires(document, schema, "outcome"),
                    expects_outcome,
                    "{method} {path} {status}: {schema}"
                );
            }
        }
    }
    for suffix in [
        "",
        "/join-prompt",
        "/tasks/{task}",
        "/knowledge/{entry}",
        "/requests/{request}",
    ] {
        let path = format!("/v1/namespaces/{{namespace}}/spaces/{{space}}{suffix}");
        let schema = &document["paths"][&path]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"];
        assert!(schema.is_object(), "{path}");
        assert!(
            !schema_requires(document, schema, "outcome"),
            "{path}: {schema}"
        );
    }
}

fn assert_cli_step_openapi(document: &Value) {
    let paths = &document["paths"];
    for (path, method, fields) in [
        (
            "/v1/me/cli-steps",
            "post",
            &[
                "id",
                "user_code",
                "verification_uri",
                "verification_uri_complete",
                "interval",
                "expires_in",
            ][..],
        ),
        ("/v1/me/cli-steps/{id}", "get", &["state"][..]),
    ] {
        let schema =
            &paths[path][method]["responses"]["200"]["content"]["application/json"]["schema"];
        let properties = resolve_schema(document, schema)["properties"]
            .as_object()
            .unwrap();
        assert_eq!(properties.len(), fields.len());
        assert!(fields.iter().all(|field| properties.contains_key(*field)));
    }
}

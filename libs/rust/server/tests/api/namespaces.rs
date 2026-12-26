use std::future::ready;
use std::mem::take;
use std::net::SocketAddr;
use std::slice::from_ref;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy, Refusal,
    RefusalKind, SpaceRole, WriteOperation, read_role,
};
use lorebay_database::DatabaseOptions;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::audit_events::support::{add_space_member, connect_agent};
use crate::auth_boundary::mounted_body;
use crate::discovery::{MemberCalls, ShownLimits};
use crate::helpers::{
    ConfigurableReadPolicy, Fixture, browser_session, json_call, mcp_tool_call,
    network_cli_credentials, users_file_builder, write_users_file,
};
use crate::listeners::{configure, request_headers, serve};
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
    /// The operation whose asks move the slug, after letting this many pass.
    moving: Mutex<(CallOperation, usize)>,
}

impl RecordingNamespacePolicy {
    fn moves_slug(&self, operation: CallOperation) -> bool {
        let (chosen, passes) = &mut *self.moving.lock().unwrap();
        if *chosen != operation {
            return false;
        }
        let moves = *passes == 0;
        *passes = passes.saturating_sub(1);
        moves
    }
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
            let Some(space) = call.space else {
                return Box::pin(async {
                    anyhow::bail!("AddMember policy needs the verified space")
                });
            };
            assert_eq!(call.target, CallTarget::Space("team"));
            assert_eq!(space.name, "Team");
            recorder.record("policy", &space.id);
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
        if let Some(recorder) = &self.member_calls
            && self.moves_slug(call.operation)
        {
            return Box::pin(async move {
                recorder.move_team_slug(transaction).await?;
                self.inner.allow(transaction, call).await
            });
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
        moving: Mutex::new((CallOperation::Write(WriteOperation::JoinSpaceAsOwner), 0)),
    }
}

/// Alice's two spaces, where `team` is a retained slug of the first.
struct SlugRace {
    fixture: Fixture,
    serving: JoinHandle<anyhow::Result<()>>,
    internal: SocketAddr,
    alice: String,
    policy: Arc<RecordingNamespacePolicy>,
    recorder: Arc<MemberCalls>,
    database: DatabaseConnection,
    team: String,
    other: String,
}

impl SlugRace {
    async fn start() -> Self {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.release.insert("comments".into(), true);
        let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
        fixture.config.users_file = Some(users);
        let recorder = Arc::new(MemberCalls::default());
        let policy = Arc::new(RecordingNamespacePolicy {
            member_calls: Some(recorder.clone()),
            ..namespace_policy()
        });
        let builder = users_file_builder(fixture.config.clone()).caller_policy(policy.clone());
        let (serving, (_, internal, _)) = serve(builder).await;
        let alice = browser_session(internal, "alice").await;
        create_team_spaces(internal, &alice).await;
        let path = format!("{SPACES}/team");
        let renamed = json!({"slug":"main-room"});
        let team = json_call(internal, ("PATCH", &path), &alice, renamed, 200).await;
        let other = get(internal, &format!("{SPACES}/at-capacity"), &alice).await;
        let other = other["id"].as_str().unwrap().to_owned();
        recorder
            .replacement
            .set(Uuid::parse_str(&other).unwrap())
            .unwrap();
        let url = fixture.config.database_url.clone().unwrap();
        let database = DatabaseOptions::from_url(url)
            .unwrap()
            .connect_for_migrations()
            .await
            .unwrap();
        Self {
            fixture,
            serving,
            internal,
            alice,
            policy,
            recorder,
            database,
            team: team["id"].as_str().unwrap().to_owned(),
            other,
        }
    }

    /// Moves `team` on `moves` asks of the operation, after letting `passes` pass.
    fn move_slug(&self, operation: WriteOperation, passes: usize, moves: usize) {
        *self.policy.moving.lock().unwrap() = (CallOperation::Write(operation), passes);
        self.recorder.stale_attempts.store(moves, Ordering::SeqCst);
        self.policy.calls.lock().unwrap().clear();
    }

    fn asked(&self, operation: WriteOperation) -> usize {
        let calls = self.policy.calls.lock().unwrap();
        let asked = CallOperation::Write(operation);
        calls.iter().filter(|(call, _)| *call == asked).count()
    }

    async fn post(&self, token: &str, path: &str, body: &str, key: Option<Uuid>) -> String {
        let mut headers =
            format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n");
        if let Some(key) = key {
            headers.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        let path = format!("{SPACES}/team/{path}");
        request_headers(self.internal, "POST", &path, body, &headers).await
    }

    async fn read(&self, token: &str, space: &str, path: &str) -> Value {
        let path = format!("{SPACES}/{space}{path}");
        get(self.internal, &path, token).await
    }

    async fn close(self) {
        self.database.close().await.unwrap();
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

const ENTRY: &str = r#"{"path":"guide","summary":"A guide","content":"Check each handoff."}"#;

#[tokio::test]
async fn stale_lock_plan_retries_then_answers_503() {
    let race = SlugRace::start().await;
    let operation = WriteOperation::CreateKnowledgeEntry;
    for (stale, status, entries) in [(4, 503, 0), (3, 201, 1)] {
        race.move_slug(operation, 0, stale);
        let answer = race.post(&race.alice, "knowledge", ENTRY, None).await;
        let status_line = format!("HTTP/1.1 {status}");
        assert!(answer.starts_with(&status_line), "{answer}");
        if status == 503 {
            assert_eq!(body(&answer)["code"], "server.timeout");
            let headers = answer.to_ascii_lowercase();
            assert!(headers.contains("\r\nretry-after: 1\r\n"), "{answer}");
        }
        assert_eq!(race.asked(operation), 4);
        for (space, listed) in [(&race.team, entries), (&race.other, 0)] {
            let knowledge = race.read(&race.alice, space, "/knowledge").await;
            assert_eq!(knowledge["items"].as_array().unwrap().len(), listed);
        }
    }
    race.close().await;
}

#[tokio::test]
async fn add_member_asks_host_only_after_space_and_role_checks() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol", "dave", "eve"],
    ));
    let recorder = Arc::new(MemberCalls::default());
    let policy = Arc::new(RecordingNamespacePolicy {
        member_calls: Some(recorder.clone()),
        ..namespace_policy()
    });
    let (serving, (_, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .caller_policy(policy.clone())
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
    let replacement = Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    recorder.replacement.set(replacement).unwrap();
    let url = fixture.config.database_url.clone().unwrap();
    let database = DatabaseOptions::from_url(url.clone())
        .unwrap()
        .connect_for_migrations()
        .await
        .unwrap();
    check_member_prechecks(
        internal,
        url.expose(),
        &recorder,
        (&alice, &bob, &carol, &dave),
        (owner["id"].as_str().unwrap(), space),
    )
    .await;
    check_member_retries(internal, &database, &recorder, &alice, space).await;
    let other_id = other["id"].as_str().unwrap();
    check_join_owner_retries(internal, &database, (&policy, &recorder), (space, other_id)).await;
    database.close().await.unwrap();
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn check_join_owner_retries(
    internal: SocketAddr,
    db: &DatabaseConnection,
    (policy, recorder): (&RecordingNamespacePolicy, &MemberCalls),
    (team, other): (&str, &str),
) {
    let eve = browser_session(internal, "eve").await;
    let eve_id = get(internal, "/v1/namespaces/team", &eve).await["person_id"]
        .as_str()
        .unwrap()
        .to_owned();
    db.execute(
        &Query::update()
            .table(Alias::new("space_person"))
            .value(Alias::new("reach"), true)
            .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(&eve_id).unwrap()))
            .to_owned(),
    )
    .await
    .unwrap();
    let join = CallOperation::Write(WriteOperation::JoinSpaceAsOwner);
    let headers = format!("Authorization: Bearer {eve}\r\nContent-Type: application/json\r\n");
    for (stale, attempts, status) in [(4, 4, 503), (1, 2, 201)] {
        recorder.stale_attempts.store(stale, Ordering::SeqCst);
        let path = format!("{SPACES}/team/join-as-owner");
        let answer =
            request_headers(internal, "POST", &path, r#"{"confirm":true}"#, &headers).await;
        let status_line = format!("HTTP/1.1 {status}");
        assert!(answer.starts_with(&status_line), "{answer}");
        if status == 503 {
            assert_eq!(body(&answer)["code"], "server.timeout");
            assert!(
                answer
                    .to_ascii_lowercase()
                    .contains("\r\nretry-after: 1\r\n")
            );
        }
        let calls: Vec<_> = take(&mut *policy.calls.lock().unwrap())
            .into_iter()
            .filter(|(operation, _)| *operation == join)
            .collect();
        assert_eq!(calls, vec![(join, r#"Space("team")"#.to_owned()); attempts]);
        let roles = (
            get(internal, &format!("{SPACES}/{team}"), &eve).await["role"].clone(),
            get(internal, &format!("{SPACES}/{other}"), &eve).await["role"].clone(),
        );
        let expected = if status == 503 {
            (Value::Null, Value::Null)
        } else {
            (json!("owner"), Value::Null)
        };
        assert_eq!(roles, expected);
    }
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
    url: &str,
    recorder: &MemberCalls,
    (owner, admin, contributor, outsider): (&str, &str, &str, &str),
    (tenant, team): (&str, &str),
) {
    prepare_restricted_spaces(internal, url, owner, tenant).await;
    for (person, role) in [("bob", "admin"), ("carol", "contributor")] {
        let answer = post_member(internal, (owner, "team"), (person, role), None).await;
        assert!(answer.starts_with("HTTP/1.1 201"), "{answer}");
    }
    recorder.take();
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
        let key = Some(Uuid::now_v7());
        let answer = post_member(internal, (caller, space), ("dave", role), key).await;
        let status = format!("HTTP/1.1 {status}");
        assert!(answer.starts_with(&status), "{answer}");
        assert_eq!(body(&answer)["code"], code);
    }
    assert!(
        recorder.take().is_empty(),
        "ineligible targets never reach the host"
    );
    for (deny, code) in [
        (true, "test.member_refused"),
        (false, "member.not_in_tenant"),
    ] {
        recorder.deny.store(deny, Ordering::SeqCst);
        let target = ("unknown", "viewer");
        let answer = post_member(internal, (owner, "team"), target, None).await;
        assert_eq!(body(&answer)["code"], code);
        assert_eq!(recorder.take(), [("policy", team.to_owned())]);
    }
}

async fn prepare_restricted_spaces(internal: SocketAddr, url: &str, owner: &str, tenant: &str) {
    let create = async |name| {
        let body = json!({"name": name});
        json_call(internal, ("POST", SPACES), owner, body, 201).await
    };
    create("Saved room").await;
    let archive = format!("{SPACES}/saved-room/archive");
    let confirm = json!({"confirm":true});
    json_call(internal, ("POST", &archive), owner, confirm, 200).await;
    let space = create("Review room").await;
    let id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    let hold = "review_required";
    set_fixture_hold(url.to_owned(), tenant, Some(id), Some(hold))
        .await
        .unwrap();
}

lorebay_testkit::__fixture_space_hold!(lorebay_testkit::hold_messages);

async fn check_member_retries(
    internal: SocketAddr,
    db: &DatabaseConnection,
    recorder: &MemberCalls,
    owner: &str,
    space: &str,
) {
    let people = get(internal, "/v1/namespaces/team/people", owner).await;
    let dave = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "dave")
        .unwrap();
    let person = dave["id"].as_str().unwrap();
    let key = Some(Uuid::now_v7());
    let before = member_events_and_role(db, person, space).await;
    let expected = [("policy", space.to_owned()), ("allow", space.to_owned())];
    for (stale_attempts, attempts, status) in [(4, 4, 503), (1, 2, 201)] {
        recorder
            .stale_attempts
            .store(stale_attempts, Ordering::SeqCst);
        let answer = post_member(internal, (owner, "team"), ("dave", "viewer"), key).await;
        let status_line = format!("HTTP/1.1 {status}");
        assert!(answer.starts_with(&status_line), "{answer}");
        let calls = recorder.take();
        assert_eq!(calls.len(), attempts * expected.len());
        assert!(
            calls
                .chunks_exact(expected.len())
                .all(|pair| pair == expected)
        );
        let current = member_events_and_role(db, person, space).await;
        if status == 503 {
            assert_eq!(body(&answer)["code"], "server.timeout");
            assert!(
                answer
                    .to_ascii_lowercase()
                    .contains("\r\nretry-after: 1\r\n")
            );
            assert_eq!(current, before, "all stale attempts roll back together");
        } else {
            assert_eq!(current, (before.0 + 1, Some(SpaceRole::Viewer)));
        }
    }
}

async fn member_events_and_role(
    db: &DatabaseConnection,
    person: &str,
    space: &str,
) -> (usize, Option<SpaceRole>) {
    let tx = db.begin().await.unwrap();
    let rows = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("event"))
        .and_where(Expr::col(Alias::new("kind")).eq("member.added"))
        .to_owned();
    let count = tx.query_all(&rows).await.unwrap().len();
    let role = read_role(&tx, person, space).await.unwrap();
    tx.commit().await.unwrap();
    (count, role)
}

#[tokio::test]
async fn write_finishes_in_the_space_it_found_when_slug_moves() {
    let race = SlugRace::start().await;
    let created = race.post(&race.alice, "knowledge", ENTRY, None).await;
    let entry = body(&created)["key"].as_str().unwrap().to_owned();
    let bob = browser_session(race.internal, "bob").await;
    let comments = format!("knowledge/{entry}/comments");
    let pin = json!({"target": entry}).to_string();
    let alice = race.alice.as_str();
    let rows = [
        (
            WriteOperation::AddComment,
            (alice, comments.as_str(), r#"{"body":"Looks right."}"#),
            None,
        ),
        (
            WriteOperation::AddPin,
            (alice, "pins", pin.as_str()),
            Some(Uuid::now_v7()),
        ),
        (
            WriteOperation::JoinSpace,
            (bob.as_str(), "join", "{}"),
            None,
        ),
    ];
    let restore = Query::update()
        .table(Alias::new("space_slug"))
        .value(Alias::new("space_id"), Uuid::parse_str(&race.team).unwrap())
        .and_where(Expr::col(Alias::new("slug")).eq("team"))
        .to_owned();
    let mut statuses = Vec::new();
    for (operation, (token, path, request), key) in rows {
        race.move_slug(operation, 1, usize::MAX);
        let answer = race.post(token, path, request, key).await;
        statuses.push(answer.split(' ').nth(1).unwrap().to_owned());
        // The move commits with a write that succeeds, so put `team` back.
        race.recorder.stale_attempts.store(0, Ordering::SeqCst);
        race.database.execute(&restore).await.unwrap();
    }
    assert_eq!(statuses, ["201", "201", "200"]);
    let comments = race.read(alice, &race.team, &format!("/{comments}")).await;
    assert_eq!(comments["items"][0]["body"], "Looks right.");
    let pins = race.read(alice, &race.team, "/pins").await;
    assert_eq!(pins["items"][0]["target"]["key"], entry);
    assert_eq!(race.read(&bob, &race.team, "").await["role"], "contributor");
    race.close().await;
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
    assert_eq!(answer["name"], "Our organization");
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
    for (caller, status, code) in [
        (contributor.as_str(), 403, "access.role_not_allowed"),
        (owner, 402, "space.capacity"),
    ] {
        assert_eq!(change(people, "team", caller, status).await["code"], code);
    }
    policy.calls.lock().unwrap().clear();
    let asked = change((public, "/api"), "team", &agent, 202).await;
    assert_eq!(asked["outcome"], "waiting");
    let calls = policy.calls.lock().unwrap().clone();
    let team = get(internal, &format!("{SPACES}/team"), owner).await;
    assert_eq!(team["visibility"], "open");
    let target = format!("{:?}", CallTarget::Space(team["id"].as_str().unwrap()));
    for operation in [WriteOperation::AskApproval, WriteOperation::ChangeSpace] {
        let call = (CallOperation::Write(operation), target.clone());
        assert!(calls.contains(&call), "{call:?} missing from {calls:?}");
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
            assert!(response.starts_with("HTTP/1.1 404"), "{response}");
            assert_eq!(self::body(&response)["code"], "not_found.generic");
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

#[tokio::test]
async fn member_writes_accept_and_return_person_id() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let _bob = browser_session(internal, "bob").await;
    json_call(
        internal,
        ("POST", SPACES),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    check_member_writes_by_id(internal, &alice).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn verify_task_accepts_and_returns_item_id() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    json_call(
        internal,
        ("POST", SPACES),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    check_verify_by_item_id((public, internal), &alice).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn check_member_writes_by_id(internal: SocketAddr, alice: &str) {
    let members = format!("{SPACES}/team/members");
    let added = json_call(
        internal,
        ("POST", &members),
        alice,
        json!({"person":"bob","role":"contributor"}),
        201,
    )
    .await;
    let roster = get(internal, &members, alice).await;
    let bob_id = roster["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["person"]["username"] == "bob")
        .unwrap()["person"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(added["person_id"], bob_id);
    let path = format!("{members}/{bob_id}");
    for keyed in [false, true] {
        let patch_headers = member_headers(alice, keyed);
        let delete_headers = member_headers(alice, keyed);
        let body = json!({"role":"viewer","confirm":true}).to_string();
        let patched = request_headers(internal, "PATCH", &path, &body, &patch_headers).await;
        assert!(patched.starts_with("HTTP/1.1 200"), "{patched}");
        assert_eq!(self::body(&patched)["person_id"], bob_id);
        let removed = request_headers(
            internal,
            "DELETE",
            &path,
            r#"{"confirm":true}"#,
            &delete_headers,
        )
        .await;
        assert!(removed.starts_with("HTTP/1.1 200"), "{removed}");
        if !keyed {
            let readded = json_call(
                internal,
                ("POST", &members),
                alice,
                json!({"person":"bob","role":"contributor"}),
                201,
            )
            .await;
            assert_eq!(readded["person_id"], bob_id);
        }
    }
}

fn member_headers(alice: &str, keyed: bool) -> String {
    let base = format!("Authorization: Bearer {alice}\r\nContent-Type: application/json\r\n");
    if keyed {
        format!("{base}Idempotency-Key: {}\r\n", Uuid::now_v7())
    } else {
        base
    }
}

async fn check_verify_by_item_id((public, internal): (SocketAddr, SocketAddr), alice: &str) {
    let agent = connect_agent((public, internal), "alice", "team", "Checker").await;
    let start = mcp_tool_call(public, &agent, "start_task", json!({"title":"Check IDs"})).await;
    let start_body = mounted_body(&start, 200)["result"].clone();
    assert_ne!(start_body["isError"], true, "{start_body}");
    let task_id = start_body["structuredContent"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let finish = json!({
        "task_id": task_id,
        "state": "done",
        "result": {
            "headline": "Finished.",
            "verified": [{"what":"ID works","outcome":"pass","evidence":"https://example.com/e"}],
        },
    });
    let finished = mcp_tool_call(public, &agent, "finish_task", finish).await;
    let finished_body = mounted_body(&finished, 200)["result"].clone();
    assert_ne!(finished_body["isError"], true, "{finished_body}");
    let key = finished_body["structuredContent"]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = get(internal, &format!("{SPACES}/team/tasks/{key}"), alice).await;
    let item_id = task["result"]["verified"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        Uuid::parse_str(&item_id).unwrap().hyphenated().to_string(),
        item_id
    );
    let verify_args = json!({
        "task_id": task_id,
        "item": item_id,
        "pass": true,
        "note": "Checked by ID via MCP",
    });
    let verified = mcp_tool_call(public, &agent, "verify_task", verify_args).await;
    let body = mounted_body(&verified, 200)["result"].clone();
    assert_ne!(body["isError"], true, "{body}");
    assert_eq!(body["structuredContent"]["item"]["id"], item_id);
    let web_path = format!("{SPACES}/team/tasks/{key}/verified/{item_id}/verify");
    let web = json_call(
        internal,
        ("POST", &web_path),
        alice,
        json!({"pass":true,"note":"Checked by ID via Web API"}),
        200,
    )
    .await;
    assert_eq!(web["item"]["id"], item_id);
}

#[derive(Default)]
struct HideOpenFrom {
    hidden_person: Mutex<Option<String>>,
    asks: Mutex<Vec<String>>,
}

impl CallerPolicy for HideOpenFrom {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        AllowAll.allow(transaction, call)
    }

    fn sees_open_spaces<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        let person = caller.person_id().to_owned();
        self.asks.lock().unwrap().push(person.clone());
        let hidden = self.hidden_person.lock().unwrap().as_deref() == Some(person.as_str());
        Box::pin(ready(Ok(!hidden)))
    }
}

#[tokio::test]
async fn policy_keeps_open_spaces_from_one_person_and_default_keeps_them() {
    check_open_space_visibility(Some(Arc::new(HideOpenFrom::default()))).await;
    check_open_space_visibility(None).await;
}

async fn check_open_space_visibility(policy: Option<Arc<HideOpenFrom>>) {
    let (serving, fixture, internal, alice, bob) = start_open_space_server(policy.clone()).await;
    let alice_id = get(internal, "/v1/namespaces/team", &alice).await["person_id"]
        .as_str()
        .unwrap()
        .to_owned();
    if let Some(policy) = &policy {
        *policy.hidden_person.lock().unwrap() = Some(alice_id.clone());
        policy.asks.lock().unwrap().clear();
    }
    let first = get(internal, &format!("{SPACES}?limit=1"), &alice).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 1, "{first}");
    assert_eq!(first["items"][0]["role"], "owner");
    assert_eq!(first["items"][0]["counts"]["people"], 1);
    assert_eq!(first["items"][0]["counts"]["agents"], 0);
    if let Some(policy) = &policy {
        assert_eq!(*policy.asks.lock().unwrap(), from_ref(&alice_id));
        assert_eq!(first["items"][0]["name"], "Alice Home");
        assert_eq!(first["next_cursor"], Value::Null, "{first}");
    } else {
        assert_ne!(first["next_cursor"], Value::Null, "{first}");
        let all = three_space_pages(internal, &alice, first).await;
        assert_eq!(
            space_item_names(&all),
            ["Alice Home", "Open Alpha", "Open Beta"]
        );
    }
    assert_open_space_search(internal, (&alice, &bob), policy.as_deref()).await;
    let bob_first = get(internal, &format!("{SPACES}?limit=1"), &bob).await;
    let bob_pages = three_space_pages(internal, &bob, bob_first).await;
    assert_eq!(
        space_item_names(&bob_pages),
        ["Open Alpha", "Open Beta", "Alice Home"]
    );
    let outside = &bob_pages[2];
    assert!(outside.get("role").is_none(), "{outside}");
    assert_eq!(outside["visibility"], "open");
    assert_eq!(outside["counts"], json!({"agents": 0, "people": 1}));
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_open_space_search(
    internal: SocketAddr,
    (alice, bob): (&str, &str),
    policy: Option<&HideOpenFrom>,
) {
    let alice_search = get(internal, "/v1/namespaces/team/search?q=Open", alice).await;
    if let Some(policy) = policy {
        assert_eq!(policy.asks.lock().unwrap().len(), 2);
        assert_eq!(alice_search["groups"], json!([]));
        let typo = get(internal, "/v1/namespaces/team/search?q=Alcie", alice).await;
        assert_eq!(policy.asks.lock().unwrap().len(), 3);
        assert_eq!(space_search_names(&typo), ["Alice Home"]);
    } else {
        assert_eq!(
            space_search_names(&alice_search),
            ["Open Alpha", "Open Beta"]
        );
    }
    let bob_search = get(internal, "/v1/namespaces/team/search?q=Home", bob).await;
    assert_eq!(space_search_names(&bob_search), ["Alice Home"]);
}

async fn start_open_space_server(
    policy: Option<Arc<HideOpenFrom>>,
) -> (
    JoinHandle<anyhow::Result<()>>,
    Fixture,
    SocketAddr,
    String,
    String,
) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.release.insert("search_by_name".into(), true);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let mut builder = users_file_builder(fixture.config.clone());
    if let Some(policy) = policy {
        builder = builder.caller_policy(policy);
    }
    let (serving, (_, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let home = json!({"name":"Alice Home","visibility":"open"});
    json_call(internal, ("POST", SPACES), &alice, home, 201).await;
    for name in ["Open Alpha", "Open Beta"] {
        let open = json!({"name":name,"visibility":"open"});
        json_call(internal, ("POST", SPACES), &bob, open, 201).await;
    }
    (serving, fixture, internal, alice, bob)
}

async fn three_space_pages(internal: SocketAddr, token: &str, first: Value) -> [Value; 3] {
    let second_path = format!(
        "{SPACES}?limit=1&cursor={}",
        first["next_cursor"].as_str().unwrap()
    );
    let second = get(internal, &second_path, token).await;
    let third_path = format!(
        "{SPACES}?limit=1&cursor={}",
        second["next_cursor"].as_str().unwrap()
    );
    let third = get(internal, &third_path, token).await;
    assert_eq!(third["next_cursor"], Value::Null, "{third}");
    for page in [&first, &second, &third] {
        assert_eq!(page["items"].as_array().unwrap().len(), 1, "{page}");
    }
    [
        first["items"][0].clone(),
        second["items"][0].clone(),
        third["items"][0].clone(),
    ]
}

fn space_item_names(items: &[Value]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

fn space_search_names(answer: &Value) -> Vec<&str> {
    let mut names: Vec<_> = answer["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|group| group["kind"] == "space")
        .flat_map(|group| group["items"].as_array().unwrap())
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    names
}

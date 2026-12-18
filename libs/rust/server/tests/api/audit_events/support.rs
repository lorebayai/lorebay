use std::collections::BTreeMap;
use std::io::Error as IoError;
use std::mem::take;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{Extensions, HeaderMap};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use lorebay_auth::{AuthState, WEB_API_SURFACE, caller_resolver, state as auth_state};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Caller, CallerResolver, Event, EventLog, EventWake, FactName,
    NewTenant, OrgRole, Position as EventPosition, RecordRef, Refs, TARGET_PUBLIC_ID, TaskTarget,
    TenantKind, delete_agent_file, delete_task, keep_moment_facts, read_events,
};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_http::ListenerKind;
use lorebay_jobs::ProcessRole;
use lorebay_server::ServerConfig;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Query};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use url::{Position, Url};
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::auth_boundary::{mounted_body, mounted_upload};
use crate::helpers::{
    ConfigurableReadPolicy, Fixture, ReadPause, browser_session, host_job, join_space_agent,
    json_call, mcp_tool_call, oauth_agent_connection, seed_library, seed_tenants, sign_in_with,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, request_headers, serve};
use crate::writes::promote_admin;

pub const POLL_DELAY: Duration = Duration::from_millis(50);
pub const WAIT_TIMEOUT: Duration = Duration::from_secs(10);
pub const EXPORT_TIMEOUT: Duration = Duration::from_secs(3);
pub const WEB_BASE: &str = "https://lorebay.test:8443/web";

pub struct AuditedWorld {
    pub fixture: Fixture,
    pub auth: AuthState,
    pub web_caller: Arc<dyn CallerResolver>,
    pub policy: Arc<ConfigurableReadPolicy>,
    pub pause: Arc<ReadPause>,
    pub alice: String,
    pub bob: String,
    pub carol: String,
    pub dave: String,
    pub alice_id: String,
    pub bob_id: String,
    pub carol_id: String,
    pub dave_id: String,
    pub tenant_id: String,
    pub public: SocketAddr,
    pub internal: SocketAddr,
    pub serving: Option<JoinHandle<anyhow::Result<()>>>,
}

impl AuditedWorld {
    pub async fn shutdown(mut self) {
        if let Some(serving) = self.serving.take() {
            stop_server(serving).await;
        }
        self.fixture.close().await;
    }
}

pub struct HostSetupIds {
    pub space_slug: String,
    pub carol_id: String,
}

#[derive(Clone)]
pub struct HostEventIds {
    pub short_link_events: Vec<(&'static str, String, String)>,
    pub token_actor_event: String,
    pub token_id: String,
    pub lorebay_event: String,
    pub facts_only_event: String,
    pub facts_only_target_id: String,
    pub erased_event: String,
    pub erased_target_id: String,
}

pub struct ExpectedEvents {
    pub alice_id: String,
    pub bob_id: String,
    pub carol_id: String,
    pub carol_token: String,
    pub visible_slug: String,
    pub shared_slug: String,
    pub shared_knowledge_key: String,
    pub alice_task: Value,
    pub direct_file_task: Value,
    pub uploaded_file: Value,
    pub direct_file: Value,
    pub created_request: Value,
    pub host_ids: HostEventIds,
}

pub async fn start_audited_server() -> AuditedWorld {
    start_audited_server_with_tenants(Vec::new()).await
}

pub async fn start_audited_server_with_tenants(tenants: Vec<NewTenant>) -> AuditedWorld {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.audit = true;
    fixture.config.bases.web = Some(WEB_BASE.into());
    if !tenants.is_empty() {
        seed_tenants(&fixture, tenants).await.unwrap();
    }
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol", "dave"],
    ));
    let pause = Arc::new(ReadPause::default());
    let policy = Arc::new(
        ConfigurableReadPolicy::new(
            "list_audit_events",
            "test.audit_refused",
            "This audit log read is refused.",
            vec!["read_tenant", "read_audit_log"],
        )
        .with_pause(pause.clone()),
    );
    let (serving, public, internal, auth, web_caller) =
        serve_with_auth(&fixture.config, policy.clone()).await;
    let [alice, bob, carol, dave] = sign_in_users(&auth).await;
    let ns = json_get(internal, "/v1/namespaces/team", &alice).await;
    let people = json_get(internal, "/v1/namespaces/team/people", &alice).await;
    let [alice_id, bob_id, carol_id, dave_id] =
        ["alice", "bob", "carol", "dave"].map(|name| person_id_of(&people, name));
    promote_admin(&fixture, &alice_id).await;
    set_person_role(public, &alice, &dave_id, "admin").await;
    AuditedWorld {
        fixture,
        auth,
        web_caller,
        policy,
        pause,
        alice,
        bob,
        carol,
        dave,
        alice_id,
        bob_id,
        carol_id,
        dave_id,
        tenant_id: ns["id"].as_str().unwrap().to_owned(),
        public,
        internal,
        serving: Some(serving),
    }
}

async fn serve_with_auth(
    config: &ServerConfig,
    policy: Arc<ConfigurableReadPolicy>,
) -> (
    JoinHandle<anyhow::Result<()>>,
    SocketAddr,
    SocketAddr,
    AuthState,
    Arc<dyn CallerResolver>,
) {
    let (send_auth, receive_auth) = oneshot::channel();
    let capture = Mutex::new(Some(send_auth));
    let (serving, (public, internal, _)) = serve(
        users_file_builder(config.clone())
            .caller_policy(policy)
            .jobs(vec![host_job(
                "audit.capture_auth",
                ProcessRole::Work,
                940,
                move |context| {
                    if let Some(tx) = capture.lock().unwrap().take() {
                        let _ = tx.send((
                            auth_state(context.parts())?,
                            caller_resolver(context.parts(), WEB_API_SURFACE)?,
                        ));
                    }
                    Ok(())
                },
            )]),
    )
    .await;
    let (auth, web_caller) = timeout(STARTUP_TIMEOUT, receive_auth)
        .await
        .unwrap()
        .unwrap();
    (serving, public.unwrap(), internal, auth, web_caller)
}

async fn sign_in_users(auth: &AuthState) -> [String; 4] {
    [
        sign_in_with(auth, "alice").await.unwrap(),
        sign_in_with(auth, "bob").await.unwrap(),
        sign_in_with(auth, "carol").await.unwrap(),
        sign_in_with(auth, "dave").await.unwrap(),
    ]
}

pub async fn resolve_caller_for_token(world: &AuditedWorld, token: &str) -> Caller {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
    let mut extensions = Extensions::new();
    extensions.insert(ListenerKind::Internal);
    world
        .web_caller
        .resolve(&headers, &extensions)
        .await
        .unwrap()
        .unwrap()
}

pub async fn stop_server(serving: JoinHandle<anyhow::Result<()>>) {
    serving.abort();
    let _ = serving.await;
}

pub async fn personal_namespace_slug(internal: SocketAddr, browser: &str) -> String {
    let namespaces = json_get(internal, "/v1/namespaces", browser).await;
    namespaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ns| ns["kind"] == "personal")
        .unwrap()["slug"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn create_space(public: SocketAddr, token: &str, name: &str) -> Value {
    json_call(
        public,
        ("POST", "/api/v1/namespaces/team/spaces"),
        token,
        json!({"name": name}),
        201,
    )
    .await
}

pub async fn add_space_member(
    public: SocketAddr,
    owner: &str,
    space_slug: &str,
    username: &str,
    role: &str,
) {
    let initial_role = if role == "admin" { "contributor" } else { role };
    json_call(
        public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space_slug}/members"),
        ),
        owner,
        json!({"person": username, "role": initial_role}),
        201,
    )
    .await;
    if role == "admin" {
        json_call(
            public,
            (
                "PATCH",
                &format!("/api/v1/namespaces/team/spaces/{space_slug}/members/{username}"),
            ),
            owner,
            json!({"role": "admin"}),
            200,
        )
        .await;
    }
}

pub async fn remove_space_member(
    public: SocketAddr,
    owner: &str,
    space_slug: &str,
    person_id: &str,
) {
    let response = request_headers(
        public,
        "DELETE",
        &format!("/api/v1/namespaces/team/spaces/{space_slug}/members/{person_id}"),
        r#"{"confirm":true}"#,
        &format!("Authorization: Bearer {owner}\r\nContent-Type: application/json\r\n"),
    )
    .await;
    assert!(
        response.starts_with("HTTP/1.1 200 ") || response.starts_with("HTTP/1.1 204 "),
        "{response}"
    );
}

pub async fn create_task(public: SocketAddr, token: &str, space: &str, title: &str) -> Value {
    json_call(
        public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/tasks"),
        ),
        token,
        json!({"title": title}),
        201,
    )
    .await
}

pub async fn create_knowledge(public: SocketAddr, token: &str, space: &str, path: &str) -> Value {
    json_call(
        public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/knowledge"),
        ),
        token,
        json!({"path": path, "summary": "summary", "content": "body"}),
        201,
    )
    .await
}

pub async fn rename_knowledge(
    public: SocketAddr,
    token: &str,
    space: &str,
    key: &str,
    new_name: &str,
) -> Value {
    json_call(
        public,
        (
            "PATCH",
            &format!("/api/v1/namespaces/team/spaces/{space}/knowledge/{key}"),
        ),
        token,
        json!({"name": new_name, "version": 1}),
        200,
    )
    .await
}

pub async fn delete_knowledge(public: SocketAddr, token: &str, space: &str, key: &str) {
    mounted_body(
        &request_headers(
            public,
            "DELETE",
            &format!("/api/v1/namespaces/team/spaces/{space}/knowledge/{key}?version=1"),
            "",
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        200,
    );
}

pub async fn upload_task_file(
    public: SocketAddr,
    agent: &str,
    task: (&str, &str),
    file: (&str, &str),
) -> Value {
    let (space, task_id) = task;
    let (name, content) = file;
    let registered = json_call(
        public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/tasks/{task_id}/upload"),
        ),
        agent,
        json!({"name": name, "description": "Audit test file", "size": content.len()}),
        201,
    )
    .await;
    let uploaded = mounted_upload(public, agent, &registered, content)
        .await
        .unwrap();
    assert!(uploaded.starts_with("HTTP/1.1 200 "), "{uploaded}");
    let url = Url::parse(registered["upload"].as_str().unwrap()).unwrap();
    let complete_path = format!("{}&sent={}", &url[Position::BeforePath..], content.len());
    let res = request_headers(
        public,
        "POST",
        &complete_path,
        "",
        &format!("Authorization: Bearer {agent}\r\n"),
    )
    .await;
    assert!(res.starts_with("HTTP/1.1 201 "), "{res}");
    registered["file"].clone()
}

pub async fn propose_knowledge(public: SocketAddr, agent_token: &str, task_id: &str) -> Value {
    let res = mcp_tool_call(
        public,
        agent_token,
        "propose_knowledge",
        json!({"rationale":"Improve the guide",
            "task_id": task_id,
            "action": "create",
            "path": "proposed-note.md",
            "summary": "Proposal for audit",
            "content": "Proposal body"
        }),
    )
    .await;
    mounted_body(&res, 200)["result"]["structuredContent"].clone()
}

pub async fn connect_agent(
    (public, internal): (SocketAddr, SocketAddr),
    username: &str,
    space: &str,
    name: &str,
) -> String {
    let browser = browser_session(internal, username).await;
    let prompt = json_get(
        internal,
        &format!("/v1/namespaces/team/spaces/{space}/join-prompt?tool=other"),
        &browser,
    )
    .await;
    let token = oauth_agent_connection((public, internal), &browser, &prompt, name).await;
    let joined = join_space_agent(
        public,
        &token,
        prompt["space"]["id"].as_str().unwrap(),
        (name, prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    let agent_id = joined["agent"]["id"].as_str().unwrap();
    json_get(
        public,
        &format!("/api/v1/namespaces/team/agents/{agent_id}/session-start"),
        &token,
    )
    .await;
    token
}

pub async fn seed_host_records(world: &AuditedWorld, setup: HostSetupIds) -> HostEventIds {
    let space = json_get(
        world.internal,
        &format!("/v1/namespaces/team/spaces/{}", setup.space_slug),
        &world.alice,
    )
    .await;
    let tenant_id = Uuid::parse_str(&world.tenant_id).unwrap();
    let space_id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    let alice_id = Uuid::parse_str(&world.alice_id).unwrap();
    let carol_id = Uuid::parse_str(&setup.carol_id).unwrap();
    let (events, facts, ids) = build_host_events(tenant_id, space_id, alice_id, carol_id);
    let erased_id = Uuid::parse_str(&ids.erased_target_id).unwrap();
    append_with_library(&world.fixture, tenant_id, &events, &facts, Some(erased_id)).await;
    ids
}

struct HostSeedIds {
    tenant_id: Uuid,
    space_id: Uuid,
    alice_id: Uuid,
    carol_id: Uuid,
}

struct HostEventSpec {
    kind: &'static str,
    occurred_at: DateTime<Utc>,
    tenant_id: Uuid,
    space_id: Option<Uuid>,
    actor: Option<Actor>,
    record: Option<RecordRef>,
}

fn build_host_events(
    tenant_id: Uuid,
    space_id: Uuid,
    alice_id: Uuid,
    carol_id: Uuid,
) -> (
    Vec<Event>,
    BTreeMap<Uuid, BTreeMap<Uuid, String>>,
    HostEventIds,
) {
    let ids = HostSeedIds {
        tenant_id,
        space_id,
        alice_id,
        carol_id,
    };
    let mut events = Vec::new();
    let mut facts = BTreeMap::new();
    let base_time = Utc::now() - ChronoDuration::milliseconds(200);
    let short_link_events = push_short_link_events(&ids, base_time, &mut events, &mut facts);
    let (token_actor_event, token_id, lorebay_event) =
        push_actor_host_events(&ids, base_time, &mut events, &mut facts);
    let (facts_only_event, facts_only_target_id, erased_event, erased_target_id) =
        push_fact_host_events(&ids, base_time, &mut events, &mut facts);
    let host_ids = HostEventIds {
        short_link_events,
        token_actor_event,
        token_id,
        lorebay_event,
        facts_only_event,
        facts_only_target_id,
        erased_event,
        erased_target_id,
    };
    (events, facts, host_ids)
}

fn push_short_link_events(
    ids: &HostSeedIds,
    base_time: DateTime<Utc>,
    events: &mut Vec<Event>,
    facts: &mut BTreeMap<Uuid, BTreeMap<Uuid, String>>,
) -> Vec<(&'static str, String, String)> {
    let mut short_link_events = Vec::new();
    for (idx, (kind, prefix)) in [
        ("task", "/t/"),
        ("request", "/r/"),
        ("knowledge", "/k/"),
        ("file", "/f/"),
        ("space", "/s/"),
        ("goal", "/g/"),
        ("suggestion", "/n/"),
    ]
    .into_iter()
    .enumerate()
    {
        let token = format!("tok-{kind}");
        let target_id = if kind == "space" {
            ids.space_id
        } else {
            Uuid::now_v7()
        };
        let event_id = Uuid::now_v7();
        events.push(host_event(
            event_id,
            HostEventSpec {
                kind: "space.changed",
                occurred_at: base_time + ChronoDuration::milliseconds(idx as i64),
                tenant_id: ids.tenant_id,
                space_id: Some(ids.space_id),
                actor: Some(person_actor(ids.alice_id, None)),
                record: Some(
                    RecordRef::builder()
                        .kind(kind)
                        .id(target_id)
                        .token(Some(token.clone()))
                        .build(),
                ),
            },
        ));
        facts.insert(
            event_id,
            BTreeMap::from([(target_id, format!("Named {kind}"))]),
        );
        short_link_events.push((
            kind,
            event_id.to_string(),
            format!("{WEB_BASE}{prefix}{token}"),
        ));
    }
    short_link_events
}

fn push_actor_host_events(
    ids: &HostSeedIds,
    base_time: DateTime<Utc>,
    events: &mut Vec<Event>,
    facts: &mut BTreeMap<Uuid, BTreeMap<Uuid, String>>,
) -> (String, String, String) {
    let (token_id, token_ev_id) = (Uuid::now_v7(), Uuid::now_v7());
    events.push(host_event(
        token_ev_id,
        HostEventSpec {
            kind: "tenant.changed",
            occurred_at: base_time + ChronoDuration::milliseconds(10),
            tenant_id: ids.tenant_id,
            space_id: None,
            actor: Some(person_actor(ids.carol_id, Some(token_id))),
            record: Some(
                RecordRef::builder()
                    .kind("tenant")
                    .id(ids.tenant_id)
                    .build(),
            ),
        },
    ));
    facts.insert(
        token_ev_id,
        BTreeMap::from([(token_id, "Deploy key".into())]),
    );

    let lorebay_ev_id = Uuid::now_v7();
    events.push(host_event(
        lorebay_ev_id,
        HostEventSpec {
            kind: "space.changed",
            occurred_at: base_time + ChronoDuration::milliseconds(11),
            tenant_id: ids.tenant_id,
            space_id: Some(ids.space_id),
            actor: None,
            record: Some(RecordRef::builder().kind("space").id(ids.space_id).build()),
        },
    ));
    (
        token_ev_id.to_string(),
        token_id.to_string(),
        lorebay_ev_id.to_string(),
    )
}

fn push_fact_host_events(
    ids: &HostSeedIds,
    base_time: DateTime<Utc>,
    events: &mut Vec<Event>,
    facts: &mut BTreeMap<Uuid, BTreeMap<Uuid, String>>,
) -> (String, String, String, String) {
    let (facts_only_target_id, facts_only_ev_id) = (Uuid::now_v7(), Uuid::now_v7());
    events.push(host_event(
        facts_only_ev_id,
        HostEventSpec {
            kind: "space.changed",
            occurred_at: base_time + ChronoDuration::milliseconds(12),
            tenant_id: ids.tenant_id,
            space_id: Some(ids.space_id),
            actor: Some(person_actor(ids.alice_id, None)),
            record: Some(
                RecordRef::builder()
                    .kind("goal")
                    .id(facts_only_target_id)
                    .key(Some("G-9".into()))
                    .build(),
            ),
        },
    ));
    facts.insert(
        facts_only_ev_id,
        BTreeMap::from([(facts_only_target_id, "Facts Only Goal".into())]),
    );

    let (erased_target_id, erased_ev_id) = (Uuid::now_v7(), Uuid::now_v7());
    events.push(host_event(
        erased_ev_id,
        HostEventSpec {
            kind: "task.changed",
            occurred_at: base_time + ChronoDuration::milliseconds(13),
            tenant_id: ids.tenant_id,
            space_id: Some(ids.space_id),
            actor: Some(person_actor(ids.alice_id, None)),
            record: Some(
                RecordRef::builder()
                    .kind("task")
                    .id(erased_target_id)
                    .key(Some("T-999".into()))
                    .build(),
            ),
        },
    ));
    facts.insert(
        erased_ev_id,
        BTreeMap::from([(erased_target_id, "Erased Secret Task".into())]),
    );
    (
        facts_only_ev_id.to_string(),
        facts_only_target_id.to_string(),
        erased_ev_id.to_string(),
        erased_target_id.to_string(),
    )
}

fn person_actor(person_id: Uuid, token_id: Option<Uuid>) -> Actor {
    Actor::builder()
        .kind(ActorKind::Person)
        .person_id(person_id)
        .token_id(token_id)
        .channel(ActorChannel::WebApi)
        .build()
}

pub async fn seed_csv_batch_events(
    world: &AuditedWorld,
    space_slug: &str,
    count: usize,
) -> Vec<String> {
    let space = json_get(
        world.internal,
        &format!("/v1/namespaces/team/spaces/{space_slug}"),
        &world.alice,
    )
    .await;
    let tenant_id = Uuid::parse_str(&world.tenant_id).unwrap();
    let space_id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    let alice_id = Uuid::parse_str(&world.alice_id).unwrap();
    let base_time =
        Utc::now() - ChronoDuration::seconds(5) - ChronoDuration::milliseconds(count as i64);
    let mut events = Vec::with_capacity(count);
    let mut facts = BTreeMap::new();
    for idx in 0..count {
        let ev_id = Uuid::now_v7();
        let target_id = Uuid::now_v7();
        events.push(host_event(
            ev_id,
            HostEventSpec {
                kind: "task.checkpoint_added",
                occurred_at: base_time + ChronoDuration::milliseconds(idx as i64),
                tenant_id,
                space_id: Some(space_id),
                actor: Some(person_actor(alice_id, None)),
                record: Some(
                    RecordRef::builder()
                        .kind("task")
                        .id(target_id)
                        .key(Some(format!("T-{}", 100 + idx)))
                        .build(),
                ),
            },
        ));
        facts.insert(
            ev_id,
            BTreeMap::from([(target_id, format!("Batch, \"Row\" {idx}"))]),
        );
    }
    let ids: Vec<String> = events.iter().map(|ev| ev.id.to_string()).collect();
    for batch in events.chunks(500) {
        append_with_library(&world.fixture, tenant_id, batch, &facts, None).await;
    }
    ids
}

pub async fn seed_csv_backpressure_rows(world: &AuditedWorld, space_slug: &str) {
    let space = json_get(
        world.internal,
        &format!("/v1/namespaces/team/spaces/{space_slug}"),
        &world.alice,
    )
    .await;
    let tenant_id = Uuid::parse_str(&world.tenant_id).unwrap();
    let space_id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    let person_id = Uuid::parse_str(&world.alice_id).unwrap();
    let at = (Utc::now() - ChronoDuration::seconds(5)).fixed_offset();
    let tx = world.auth.database.begin_write().await.unwrap();
    for _ in 0..16 {
        let mut insert = Query::insert();
        insert.into_table(Alias::new("audit_event")).columns(
            [
                "event_id",
                "tenant_id",
                "kind",
                "actor_kind",
                "actor_person_id",
                "space_id",
                "target_kind",
                "target_id",
                "codes",
                "is_deletion",
                "occurred_at",
                "created_at",
            ]
            .map(Alias::new),
        );
        for _ in 0..500 {
            insert.values_panic([
                Uuid::now_v7().into(),
                tenant_id.into(),
                "space.changed".into(),
                "person".into(),
                person_id.into(),
                space_id.into(),
                "space".into(),
                space_id.into(),
                json!({}).into(),
                false.into(),
                at.into(),
                at.into(),
            ]);
        }
        tx.execute(&insert).await.unwrap();
    }
    world.auth.database.commit_write(tx).await.unwrap();
}

async fn append_with_library(
    fixture: &Fixture,
    tenant_id: Uuid,
    events: &[Event],
    facts: &BTreeMap<Uuid, BTreeMap<Uuid, String>>,
    erased_record: Option<Uuid>,
) {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let db = Database::connect(&options).await.unwrap();
    let log = EventLog::new(Vec::new(), EventWake::default());
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    db.write(async |tx| {
        if let Some(record_id) = erased_record {
            let erasure = Erasure::builder()
                .scope(
                    Scope::builder()
                        .kind(ScopeKind::Record)
                        .id(record_id)
                        .build(),
                )
                .tenant_id(Some(tenant_id))
                .space_id(None)
                .cause(ErasureCause::Erasure)
                .class(PurgeClass::Hour)
                .build();
            erase(tx, &registry, &[erasure], &ErasureParts::new())
                .await
                .map_err(IoError::other)?;
        }
        for ev in events {
            if let Some(names) = facts.get(&ev.id) {
                let names = host_fact_names(ev, names);
                keep_moment_facts(tx, ev, &names)
                    .await
                    .map_err(IoError::other)?;
            }
        }
        log.append(tx, events).await.map_err(IoError::other)?;
        Ok::<_, IoError>(())
    })
    .await
    .unwrap();
    let _ = db.connection().clone().close().await;
}

fn host_fact_names(event: &Event, names: &BTreeMap<Uuid, String>) -> BTreeMap<Uuid, FactName> {
    names
        .iter()
        .map(|(id, name)| {
            let kind = match event
                .refs
                .record
                .as_ref()
                .filter(|r| r.id == *id)
                .map(|r| r.kind.as_str())
            {
                Some("file") => ScopeKind::File,
                Some("space") => ScopeKind::Space,
                _ => ScopeKind::Record,
            };
            let scopes = if Some(*id) == event.tenant_id {
                Vec::new()
            } else if kind == ScopeKind::Space {
                vec![Scope { kind, id: *id }]
            } else {
                event
                    .refs
                    .space_id
                    .map(|id| Scope {
                        kind: ScopeKind::Space,
                        id,
                    })
                    .into_iter()
                    .chain([Scope { kind, id: *id }])
                    .collect()
            };
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes,
                },
            )
        })
        .collect()
}

pub async fn delete_task_in_host(world: &AuditedWorld, space_slug: &str, task_id: &str) -> Uuid {
    let options =
        DatabaseOptions::from_url(world.fixture.config.database_url.clone().unwrap()).unwrap();
    let db = Database::connect(&options).await.unwrap();
    let library = seed_library(&world.fixture, &db).await.unwrap();
    let task_scope = read_events(db.connection(), EventPosition::START, 1_000)
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.metadata.get(TARGET_PUBLIC_ID).and_then(Value::as_str) == Some(task_id))
        .and_then(|event| event.refs.record)
        .unwrap()
        .id;
    let caller = Caller::builder()
        .tenant_id(world.tenant_id.clone())
        .person_id(world.alice_id.clone())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .build();
    library
        .run_write(async |write| {
            delete_task(
                write,
                &caller,
                TaskTarget {
                    path_space: Some(space_slug),
                    task_id,
                },
            )
            .await
        })
        .await
        .unwrap();
    let _ = db.connection().clone().close().await;
    task_scope
}

pub async fn delete_agent_file_in_host(
    world: &AuditedWorld,
    space_slug: &str,
    task_id: &str,
    file_key: &str,
) {
    let options =
        DatabaseOptions::from_url(world.fixture.config.database_url.clone().unwrap()).unwrap();
    let db = Database::connect(&options).await.unwrap();
    let library = seed_library(&world.fixture, &db).await.unwrap();
    let caller = host_alice_caller(world);
    library
        .run_write(async |write| {
            delete_agent_file(
                write,
                &caller,
                TaskTarget {
                    path_space: Some(space_slug),
                    task_id,
                },
                file_key,
            )
            .await
        })
        .await
        .unwrap();
    let _ = db.connection().clone().close().await;
}

pub async fn erase_scope_in_host(
    world: &AuditedWorld,
    kind: ScopeKind,
    id: &str,
    cause: ErasureCause,
) {
    let options =
        DatabaseOptions::from_url(world.fixture.config.database_url.clone().unwrap()).unwrap();
    let db = Database::connect(&options).await.unwrap();
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let tenant_id = Uuid::parse_str(&world.tenant_id).unwrap();
    let target_id = Uuid::parse_str(id).unwrap();
    db.write(async |tx| {
        let erasure = Erasure::builder()
            .scope(Scope::builder().kind(kind).id(target_id).build())
            .tenant_id(Some(tenant_id))
            .space_id(None)
            .cause(cause)
            .class(PurgeClass::Hour)
            .build();
        erase(tx, &registry, &[erasure], &ErasureParts::new())
            .await
            .map_err(IoError::other)
    })
    .await
    .unwrap();
    let _ = db.connection().clone().close().await;
}

fn host_alice_caller(world: &AuditedWorld) -> Caller {
    Caller::builder()
        .tenant_id(world.tenant_id.clone())
        .person_id(world.alice_id.clone())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .build()
}

pub async fn restart_with_accounts(world: &mut AuditedWorld) {
    stop_server(world.serving.take().unwrap()).await;
    world.fixture.config.users_file = None;
    let (serving, public, internal, auth, web_caller) =
        serve_with_auth(&world.fixture.config, world.policy.clone()).await;
    world.serving = Some(serving);
    world.public = public;
    world.internal = internal;
    world.auth = auth;
    world.web_caller = web_caller;
}

pub async fn set_person_role(public: SocketAddr, admin: &str, person_id: &str, role: &str) {
    json_call(
        public,
        (
            "PATCH",
            &format!("/api/v1/namespaces/team/people/{person_id}"),
        ),
        admin,
        json!({"role": role}),
        200,
    )
    .await;
}

pub async fn demote_person(public: SocketAddr, admin: &str, person_id: &str) {
    set_person_role(public, admin, person_id, "member").await;
}

fn host_event(id: Uuid, spec: HostEventSpec) -> Event {
    Event::builder()
        .id(id)
        .kind(spec.kind)
        .schema_version(1_i16)
        .operation("HostAuditFixture")
        .occurred_at(spec.occurred_at)
        .tenant_id(Some(spec.tenant_id))
        .actor(spec.actor)
        .refs(
            Refs::builder()
                .space_id(spec.space_id)
                .record(spec.record)
                .build(),
        )
        .build()
}

pub async fn wait_for_events(address: SocketAddr, token: &str, expected: &ExpectedEvents) {
    wait_for_items(
        address,
        token,
        "/v1/namespaces/team/audit-events?limit=50",
        14,
    )
    .await;
    wait_for_items(
        address,
        token,
        "/v1/namespaces/team/audit-events?kind=task.started",
        3,
    )
    .await;
    wait_for_items(
        address,
        token,
        "/v1/namespaces/team/audit-events?kind=file.uploaded",
        2,
    )
    .await;
    wait_for_items(
        address,
        token,
        "/v1/namespaces/team/audit-events?kind=request.created",
        1,
    )
    .await;
    wait_for_event_id(address, token, &expected.host_ids.erased_event).await;
}

pub async fn wait_for_event_id(address: SocketAddr, token: &str, event_id: &str) -> Value {
    timeout(WAIT_TIMEOUT, async {
        loop {
            let page = json_get(address, "/v1/namespaces/team/audit-events?limit=100", token).await;
            if page["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["event_id"] == event_id)
            {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("event {event_id} should appear in audit log within timeout"))
}

pub async fn wait_for_hidden_events(address: SocketAddr, token: &str, min_hidden: u64) -> Value {
    timeout(WAIT_TIMEOUT, async {
        loop {
            let page = json_get(address, "/v1/namespaces/team/audit-events?limit=100", token).await;
            if page["hidden"]["events"].as_u64().unwrap_or(0) >= min_hidden {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .expect("hidden audit entries should appear within timeout")
}

pub async fn wait_for_items(
    address: SocketAddr,
    token: &str,
    path: &str,
    min_items: usize,
) -> Value {
    timeout(WAIT_TIMEOUT, async {
        loop {
            let page = json_get(address, path, token).await;
            if page["items"].as_array().unwrap().len() >= min_items {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .expect("audit entries should appear within timeout")
}

pub async fn wait_for_export_count_until(
    address: SocketAddr,
    token: &str,
    expected_count: usize,
    deadline: Instant,
) -> Value {
    let remaining = deadline.saturating_duration_since(Instant::now());
    timeout(remaining, async {
        loop {
            let page = json_get(
                address,
                "/v1/namespaces/team/audit-events?kind=audit_log.exported&limit=50",
                token,
            )
            .await;
            if page["items"].as_array().unwrap().len() >= expected_count {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .expect("audit_log.exported entry should appear within 3 seconds")
}

pub async fn json_get(address: SocketAddr, path: &str, token: &str) -> Value {
    let response = raw_get(address, path, token, "").await;
    mounted_body(&response, 200)
}

pub async fn problem_get(address: SocketAddr, path: &str, token: &str, status: u16) -> Value {
    let response = raw_get(address, path, token, "").await;
    mounted_body(&response, status)
}

pub async fn raw_get(address: SocketAddr, path: &str, token: &str, extra_headers: &str) -> String {
    request_headers(
        address,
        "GET",
        path,
        "",
        &format!("Authorization: Bearer {token}\r\n{extra_headers}"),
    )
    .await
}

pub fn decode_http_body(response: &str) -> (String, String) {
    let (head, raw_body) = response.split_once("\r\n\r\n").unwrap();
    let body = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(raw_body)
    } else {
        raw_body.to_owned()
    };
    (head.to_owned(), body)
}

fn decode_chunked(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size_line, after_size)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size_line.trim(), 16).unwrap();
        if size == 0 {
            break;
        }
        out.push_str(&after_size[..size]);
        rest = &after_size[size + 2..];
    }
    out
}

pub fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' && chars.peek() == Some(&'"') {
                chars.next();
                cell.push('"');
            } else if ch == '"' {
                in_quotes = false;
            } else {
                cell.push(ch);
            }
        } else if ch == '"' && cell.is_empty() {
            in_quotes = true;
        } else if ch == ',' {
            row.push(take(&mut cell));
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(take(&mut cell));
            rows.push(take(&mut row));
        } else {
            cell.push(ch);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn person_id_of(people: &Value, username: &str) -> String {
    people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == username)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

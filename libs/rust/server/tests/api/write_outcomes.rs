use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallTarget, CallerPolicy, Refusal, RefusalKind,
    decode_task_id,
};
use lorebay_messages::message;
use lorebay_server::{AgentWriteOutcome, AgentWriteOutcomeKind, WriteOutcomeObserver};
use lorebay_types::Surface;
use serde_json::{Value, json};
use tokio::runtime::Builder;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use crate::auth_boundary::{CREDENTIAL_REDIRECT, mounted_request};
use crate::helpers::{
    Fixture, browser_session, consent_oauth_code, exchange_oauth_code, join_space_agent, json_call,
    mcp_tool_call, oauth_agent_connection, users_file_builder, write_users_file,
};
use crate::languages::{HOST, messages};
use crate::listeners::{configure, serve};

const RECEIVE_TIMEOUT: Duration = Duration::from_secs(10);
const SPACES: &str = "/api/v1/namespaces/team/spaces";
const TEAM_SPACES: &str = "/v1/namespaces/team/spaces";
// Debug builds of the in-process server's deepest MCP writes exceed the 2 MiB default libtest
// stack; match the daemon's 4 MiB worker stack.
const TEST_STACK_BYTES: usize = 4 * 1024 * 1024;

struct ChannelObserver {
    sender: mpsc::UnboundedSender<AgentWriteOutcome>,
    gate: Option<(Arc<Notify>, Arc<Notify>)>,
    fail: bool,
}

impl WriteOutcomeObserver for ChannelObserver {
    fn observe(&self, outcome: AgentWriteOutcome) -> BoxFuture<'_, Result<()>> {
        let sender = self.sender.clone();
        let gate = self.gate.clone();
        let fail = self.fail;
        Box::pin(async move {
            if let Some((entered, release)) = gate {
                entered.notify_one();
                release.notified().await;
            }
            let _ = sender.send(outcome);
            if fail {
                return Err(anyhow::anyhow!("observer boom"));
            }
            Ok(())
        })
    }
}

struct RefuseJoinPolicy;

impl CallerPolicy for RefuseJoinPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        caller: &'a lorebay_core::Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let allowance = if matches!(call.target, CallTarget::AgentJoin { .. }) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("ref.hold")
                    .sentence(message!(messages, "ref-hold"))
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        Box::pin(ready(Ok(allowance)))
    }
}

struct World {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    public: SocketAddr,
    internal: SocketAddr,
    alice: String,
}

impl World {
    async fn start(
        observer: Option<Arc<dyn WriteOutcomeObserver>>,
        release_off: &[Surface],
        configure_extra: impl FnOnce(&mut lorebay_server::ServerConfig),
        policy: Option<Arc<dyn CallerPolicy>>,
    ) -> Result<Self> {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        for surface in release_off {
            fixture.config.release.insert(surface.0.to_owned(), false);
        }
        configure_extra(&mut fixture.config);
        let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
        fixture.config.users_file = Some(users);
        let mut builder = users_file_builder(fixture.config.clone());
        if let Some(observer) = observer {
            builder = builder.on_write_outcome(observer);
        }
        if let Some(policy) = policy {
            builder = builder.catalogs(HOST).caller_policy(policy);
        }
        let (serving, (public, internal, _)) = serve(builder).await;
        let public = public.context("missing public listener")?;
        let alice = browser_session(internal, "alice").await;
        Ok(Self {
            fixture,
            serving,
            public,
            internal,
            alice,
        })
    }

    async fn start_recording() -> Result<(Self, mpsc::UnboundedReceiver<AgentWriteOutcome>)> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let observer = Arc::new(ChannelObserver {
            sender,
            gate: None,
            fail: false,
        });
        let world = Self::start(Some(observer), &[], |_| {}, None).await?;
        Ok((world, receiver))
    }

    async fn create_space(&self, name: &str) -> Result<(String, String)> {
        let created = json_call(
            self.internal,
            ("POST", TEAM_SPACES),
            &self.alice,
            json!({ "name": name }),
            201,
        )
        .await;
        let id = created["id"].as_str().context("space id")?.to_owned();
        let prompt_path = format!("{TEAM_SPACES}/{id}/join-prompt?tool=other");
        let prompt = json_call(
            self.internal,
            ("GET", &prompt_path),
            &self.alice,
            Value::Null,
            200,
        )
        .await;
        let code = prompt["join_code"]
            .as_str()
            .context("join code")?
            .to_owned();
        Ok((id, code))
    }

    async fn connect_agent(&self, name: &str) -> Result<String> {
        let prompt = json_call(
            self.internal,
            ("GET", "/v1/namespaces/team/join-prompt?tool=other"),
            &self.alice,
            Value::Null,
            200,
        )
        .await;
        Ok(oauth_agent_connection((self.public, self.internal), &self.alice, &prompt, name).await)
    }

    async fn connect_agent_with_software(&self, name: &str, software: &str) -> Result<String> {
        let path = format!("/v1/namespaces/team/join-prompt?tool={software}");
        let prompt = json_call(self.internal, ("GET", &path), &self.alice, Value::Null, 200).await;
        let registered = json_call(
            self.public,
            ("POST", "/api/oauth/register"),
            "",
            json!({
                "client_name": name,
                "software_id": software,
                "redirect_uris": [CREDENTIAL_REDIRECT],
                "token_endpoint_auth_method": "none"
            }),
            201,
        )
        .await;
        let client = registered["client_id"].as_str().context("client id")?;
        let resource = prompt["mcp_address"].as_str().context("mcp address")?;
        let code = consent_oauth_code(self.internal, &self.alice, client, resource).await;
        Ok(exchange_oauth_code(self.public, client, &code).await)
    }

    async fn join(&self, token: &str, space_id: &str, name: &str, code: &str) -> Result<String> {
        let joined = join_space_agent(self.public, token, space_id, (name, code, 200)).await;
        joined["agent"]["id"]
            .as_str()
            .map(str::to_owned)
            .context("joined agent id")
    }

    async fn close(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

async fn next_outcome(
    receiver: &mut mpsc::UnboundedReceiver<AgentWriteOutcome>,
) -> Result<AgentWriteOutcome> {
    timeout(RECEIVE_TIMEOUT, receiver.recv())
        .await
        .context("timed out waiting for write outcome")?
        .context("write outcome channel closed")
}

async fn keyed_agent_call(
    public: SocketAddr,
    target: (&str, &str),
    (token, agent_id, key): (&str, &str, Option<&str>),
    body: Value,
) -> String {
    let mut headers = format!("Content-Type: application/json\r\nLorebay-Agent: {agent_id}\r\n");
    if let Some(key) = key {
        headers.push_str(&format!("Idempotency-Key: {key}\r\n"));
    }
    let payload = body.to_string();
    mounted_request(
        public,
        (target.0, target.1, Some(token), &headers, &payload),
    )
    .await
}

async fn drain_until(
    receiver: &mut mpsc::UnboundedReceiver<AgentWriteOutcome>,
    operation: &str,
) -> Result<AgentWriteOutcome> {
    loop {
        let item = next_outcome(receiver).await?;
        if item.operation == operation {
            return Ok(item);
        }
    }
}

async fn setup_task(
    world: &World,
    space_id: &str,
    token: &str,
    agent_id: &str,
) -> Result<(String, Uuid)> {
    let path = format!("{SPACES}/{space_id}/tasks");
    let raw = keyed_agent_call(
        world.public,
        ("POST", &path),
        (token, agent_id, None),
        json!({ "title": "Write report" }),
    )
    .await;
    let (_, body) = raw.split_once("\r\n\r\n").context("missing body")?;
    let parsed: Value = serde_json::from_str(body)?;
    let task_id = parsed["task_id"].as_str().context("task id")?.to_owned();
    let task_uuid = decode_task_id(&task_id).context("decode task id")?;
    Ok((task_id, task_uuid))
}

async fn mcp_change_task(
    world: &World,
    (token, agent_id, task_id): (&str, &str, &str),
    title: &str,
    key: Option<&str>,
) -> String {
    let mut args = json!({ "agent_id": agent_id, "task_id": task_id, "title": title });
    if let Some(key) = key {
        args["idempotency_key"] = json!(key);
    }
    mcp_tool_call(world.public, token, "change_task", args).await
}

#[tokio::test]
async fn mcp_refused_then_committed_and_replayed_reports_same_operation_and_target() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("Mcp").await.unwrap();
    let token = world
        .connect_agent_with_software("Claude Code", "claude-code")
        .await
        .unwrap();
    let agent_id = world
        .join(&token, &space_id, "McpWriter", &code)
        .await
        .unwrap();
    let (task_id, task_uuid) = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let key = Uuid::now_v7().to_string();

    let bad = mcp_change_task(&world, (&token, &agent_id, &task_id), "   ", None).await;
    assert!(bad.contains("isError\":true"), "{bad}");
    let first = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert!(matches!(
        first.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert_eq!(first.vendor_code.as_deref(), Some("claude"));
    assert_eq!(first.target_id, Some(task_uuid));
    assert!(!first.replayed);

    let ok = mcp_change_task(&world, (&token, &agent_id, &task_id), "Updated", Some(&key)).await;
    assert!(!ok.contains("isError\":true"), "{ok}");
    let second = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert_eq!(second.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(second.target_id, Some(task_uuid));
    assert_eq!(second.agent_id, Some(Uuid::parse_str(&agent_id).unwrap()));
    assert!(!second.replayed);

    let replay =
        mcp_change_task(&world, (&token, &agent_id, &task_id), "Updated", Some(&key)).await;
    assert!(!replay.contains("isError\":true"), "{replay}");
    let third = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert_eq!(third.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(third.target_id, Some(task_uuid));
    assert!(third.replayed);
    assert_eq!(first.agent_sign_in_id, third.agent_sign_in_id);
    world.close().await;
}

#[tokio::test]
async fn web_api_write_reports_refusal_success_and_replay() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("Web").await.unwrap();
    let token = world.connect_agent("WebWriter").await.unwrap();
    let agent_id = world
        .join(&token, &space_id, "WebWriter", &code)
        .await
        .unwrap();
    let (task_id, task_uuid) = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let path = format!("{SPACES}/{space_id}/tasks/{task_id}");
    let key = Uuid::now_v7().to_string();

    let bad = keyed_agent_call(
        world.public,
        ("PATCH", &path),
        (&token, &agent_id, None),
        json!({ "title": "   " }),
    )
    .await;
    assert!(bad.starts_with("HTTP/1.1 422 "), "{bad}");
    let first = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert!(matches!(
        first.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert_eq!(first.target_id, Some(task_uuid));
    assert!(!first.replayed);

    let ok = keyed_agent_call(
        world.public,
        ("PATCH", &path),
        (&token, &agent_id, Some(&key)),
        json!({ "title": "Renamed" }),
    )
    .await;
    assert!(ok.starts_with("HTTP/1.1 200 "), "{ok}");
    let second = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert_eq!(second.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(second.target_id, Some(task_uuid));
    assert!(!second.replayed);

    let replay = keyed_agent_call(
        world.public,
        ("PATCH", &path),
        (&token, &agent_id, Some(&key)),
        json!({ "title": "Renamed" }),
    )
    .await;
    assert!(replay.starts_with("HTTP/1.1 200 "), "{replay}");
    let third = drain_until(&mut receiver, "ChangeTask").await.unwrap();
    assert_eq!(third.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(third.target_id, Some(task_uuid));
    assert!(third.replayed);
    world.close().await;
}

#[tokio::test]
async fn side_row_refusal_reports_refused_never_succeeded() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let observer = Arc::new(ChannelObserver {
        sender,
        gate: None,
        fail: false,
    });
    let policy = Arc::new(RefuseJoinPolicy);
    let world = World::start(Some(observer), &[], |_| {}, Some(policy))
        .await
        .unwrap();
    let (space_id, code) = world.create_space("SideRow").await.unwrap();
    let token = world.connect_agent("SideRowTool").await.unwrap();
    let refused_body = join_space_agent(
        world.public,
        &token,
        &space_id,
        ("RefusedAgent", &code, 403),
    )
    .await;
    assert_eq!(refused_body["code"], "ref.hold");
    let refused = drain_until(&mut receiver, "JoinSpace").await.unwrap();
    assert_eq!(
        refused.outcome,
        AgentWriteOutcomeKind::Refused {
            code: "ref.hold".to_owned()
        }
    );
    assert!(refused.agent_id.is_none());
    assert_eq!(refused.target_id, Some(Uuid::parse_str(&space_id).unwrap()));
    world.close().await;
}

#[tokio::test]
async fn pre_agent_refusal_reports_sign_in_without_agent() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, _code) = world.create_space("PreAgent").await.unwrap();
    let token = world.connect_agent("NewConn").await.unwrap();
    let refused = join_space_agent(
        world.public,
        &token,
        &space_id,
        ("NewAgent", "WRONG-CODE", 409),
    )
    .await;
    assert_eq!(refused["code"], "space.join_code_invalid");
    let observed = drain_until(&mut receiver, "JoinSpace").await.unwrap();
    assert!(matches!(
        observed.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert!(observed.agent_id.is_none());
    assert_eq!(
        observed.target_id,
        Some(Uuid::parse_str(&space_id).unwrap())
    );
    world.close().await;
}

#[tokio::test]
async fn bulk_up_to_date_emits_nothing_when_all_succeed() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("Bulk").await.unwrap();
    let token = world.connect_agent("BulkAgent").await.unwrap();
    let agent_id = world
        .join(&token, &space_id, "BulkAgent", &code)
        .await
        .unwrap();
    let _ = drain_until(&mut receiver, "JoinSpace").await.unwrap();
    let knowledge_path = format!("{TEAM_SPACES}/{space_id}/knowledge");
    let first = json_call(
        world.internal,
        ("POST", &knowledge_path),
        &world.alice,
        json!({ "path": "alpha", "summary": "Alpha", "content": "alpha" }),
        201,
    )
    .await;
    let second = json_call(
        world.internal,
        ("POST", &knowledge_path),
        &world.alice,
        json!({ "path": "beta", "summary": "Beta", "content": "beta" }),
        201,
    )
    .await;
    let bulk = mcp_tool_call(
        world.public,
        &token,
        "up_to_date_knowledge",
        json!({
            "agent_id": agent_id,
            "space_id": space_id,
            "entry_id": first["id"],
            "version": 1,
            "quote": "Alice confirmed both entries are current",
            "entries": [{ "entry": second["id"], "version": 1 }]
        }),
    )
    .await;
    assert!(bulk.contains("\"outcome\":\"done\""), "{bulk}");
    // Follow with a sentinel write to prove no bulk event was queued before it.
    let _ = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let sentinel = next_outcome(&mut receiver).await.unwrap();
    assert_eq!(sentinel.operation, "StartTask");
    world.close().await;
}

#[tokio::test]
async fn person_calls_emit_nothing() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("PersonOnly").await.unwrap();
    let _entry = json_call(
        world.internal,
        ("POST", &format!("{TEAM_SPACES}/{space_id}/knowledge")),
        &world.alice,
        json!({ "path": "note", "summary": "Note", "content": "body" }),
        201,
    )
    .await;
    let token = world.connect_agent("SentinelAgent").await.unwrap();
    world
        .join(&token, &space_id, "SentinelAgent", &code)
        .await
        .unwrap();
    let first = next_outcome(&mut receiver).await.unwrap();
    assert_eq!(first.operation, "JoinSpace");
    world.close().await;
}

#[tokio::test]
async fn excluded_errors_emit_nothing() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let observer = Arc::new(ChannelObserver {
        sender,
        gate: None,
        fail: false,
    });
    let world = World::start(Some(observer), &[Surface("suggestions")], |_| {}, None)
        .await
        .unwrap();
    let (space_id, code) = world.create_space("Excluded").await.unwrap();
    let token = world.connect_agent("ExclAgent").await.unwrap();
    let agent_id = world
        .join(&token, &space_id, "ExclAgent", &code)
        .await
        .unwrap();
    let _ = drain_until(&mut receiver, "JoinSpace").await.unwrap();
    let (task_id, _) = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let _ = drain_until(&mut receiver, "StartTask").await.unwrap();
    let unauth_path = format!("{SPACES}/{space_id}/tasks");
    let unauth = mounted_request(
        world.public,
        (
            "POST",
            &unauth_path,
            None,
            "Content-Type: application/json\r\n",
            "{}",
        ),
    )
    .await;
    assert!(unauth.starts_with("HTTP/1.1 401 "), "{unauth}");
    let closed_path = format!("{SPACES}/{space_id}/tasks/{task_id}/suggestions");
    let closed = keyed_agent_call(
        world.public,
        ("POST", &closed_path),
        (&token, &agent_id, None),
        json!({ "words": "Blocked by gate" }),
    )
    .await;
    assert!(closed.starts_with("HTTP/1.1 501 "), "{closed}");
    let sentinel = mcp_tool_call(
        world.public,
        &token,
        "create_space",
        json!({ "agent_id": agent_id, "name": "Sentinel" }),
    )
    .await;
    assert!(!sentinel.contains("isError\":true"), "{sentinel}");
    let observed = next_outcome(&mut receiver).await.unwrap();
    assert_eq!(observed.operation, "CreateSpace");
    world.close().await;
}

#[tokio::test]
async fn failing_and_delayed_observer_does_not_affect_response() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let observer = Arc::new(ChannelObserver {
        sender,
        gate: Some((Arc::clone(&entered), Arc::clone(&release))),
        fail: true,
    });
    let world = World::start(Some(observer), &[], |_| {}, None)
        .await
        .unwrap();
    let (space_id, code) = world.create_space("Delayed").await.unwrap();
    let token = world.connect_agent("SlowAgent").await.unwrap();

    let joined = join_space_agent(world.public, &token, &space_id, ("SlowAgent", &code, 200)).await;
    assert_eq!(joined["outcome"], "done");
    timeout(RECEIVE_TIMEOUT, entered.notified()).await.unwrap();
    release.notify_one();
    let delivered = next_outcome(&mut receiver).await.unwrap();
    assert_eq!(delivered.operation, "JoinSpace");
    assert_eq!(delivered.outcome, AgentWriteOutcomeKind::Succeeded);
    world.close().await;
}

#[tokio::test]
async fn rate_limited_writes_emit_nothing() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let observer = Arc::new(ChannelObserver {
        sender,
        gate: None,
        fail: false,
    });
    let world = World::start(
        Some(observer),
        &[],
        |config| config.agents.writes_per_minute = Some(1),
        None,
    )
    .await
    .unwrap();
    let (space_id, code) = world.create_space("RateLimit").await.unwrap();
    let first_token = world.connect_agent("AgentOne").await.unwrap();
    let first_agent = world
        .join(&first_token, &space_id, "AgentOne", &code)
        .await
        .unwrap();
    let _ = drain_until(&mut receiver, "JoinSpace").await.unwrap();
    let limited = keyed_agent_call(
        world.public,
        ("POST", &format!("{SPACES}/{space_id}/tasks")),
        (&first_token, &first_agent, None),
        json!({ "title": "Over limit" }),
    )
    .await;
    assert!(limited.starts_with("HTTP/1.1 429 "), "{limited}");
    let second_token = world.connect_agent("AgentTwo").await.unwrap();
    world
        .join(&second_token, &space_id, "AgentTwo", &code)
        .await
        .unwrap();
    let sentinel = next_outcome(&mut receiver).await.unwrap();
    assert_eq!(sentinel.operation, "JoinSpace");
    world.close().await;
}

#[tokio::test]
async fn default_server_without_observer_serves_writes() {
    let world = World::start(None, &[], |_| {}, None).await.unwrap();
    let (space_id, code) = world.create_space("NoObserver").await.unwrap();
    let token = world.connect_agent("PlainAgent").await.unwrap();
    let agent_id = world
        .join(&token, &space_id, "PlainAgent", &code)
        .await
        .unwrap();
    let (task_id, _) = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let mcp = mcp_tool_call(
        world.public,
        &token,
        "change_task",
        json!({ "agent_id": agent_id, "task_id": task_id, "title": "Still works" }),
    )
    .await;
    assert!(!mcp.contains("isError\":true"), "{mcp}");
    world.close().await;
}

async fn setup_goal_proposal(
    world: &World,
    (space_id, token, agent_id): (&str, &str, &str),
) -> Result<(String, String, Uuid)> {
    let raw = mcp_tool_call(
        world.public,
        token,
        "propose_goal",
        json!({
            "agent_id": agent_id,
            "space_id": space_id,
            "title": "Proposal target goal",
            "outcome": { "parts": [{ "inferred": "Outcome" }] },
            "checks": [{ "wording": { "parts": [{ "inferred": "Check one" }] } }],
            "due": "2099-12-31",
        }),
    )
    .await;
    let body = raw.split_once("\r\n\r\n").context("missing body")?.1;
    let parsed: Value = serde_json::from_str(body)?;
    let goal_id = parsed["result"]["structuredContent"]["id"]
        .as_str()
        .context("proposed goal id")?
        .to_owned();
    let reqs_path = format!("{TEAM_SPACES}/{space_id}/requests");
    let list = json_call(
        world.internal,
        ("GET", &reqs_path),
        &world.alice,
        Value::Null,
        200,
    )
    .await;
    let request_id = list["items"][0]["id"]
        .as_str()
        .context("request id")?
        .to_owned();
    let request_uuid = Uuid::parse_str(&request_id)?;
    Ok((goal_id, request_id, request_uuid))
}

async fn assert_refusal_success_replay_target(
    world: &World,
    receiver: &mut mpsc::UnboundedReceiver<AgentWriteOutcome>,
    (token, operation, target_uuid): (&str, &str, Uuid),
    (tool, bad_args, mut good_args): (&str, Value, Value),
) -> Result<()> {
    let bad = mcp_tool_call(world.public, token, tool, bad_args).await;
    assert!(bad.contains("isError\":true"), "{tool} bad: {bad}");
    if let Some((_, body)) = bad.split_once("\r\n\r\n")
        && let Ok(parsed) = serde_json::from_str::<Value>(body)
        && let Some(preview) = parsed["result"]["structuredContent"].get("preview")
    {
        good_args["confirm"] = json!(true);
        good_args["preview"] = preview.clone();
    }
    let first = drain_until(receiver, operation).await?;
    assert!(matches!(
        first.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert_eq!(first.target_id, Some(target_uuid), "{tool} refusal");
    assert!(!first.replayed);

    let ok = mcp_tool_call(world.public, token, tool, good_args.clone()).await;
    assert!(!ok.contains("isError\":true"), "{tool} ok: {ok}");
    let second = drain_until(receiver, operation).await?;
    assert_eq!(second.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(second.target_id, Some(target_uuid), "{tool} success");
    assert!(!second.replayed);

    let replay = mcp_tool_call(world.public, token, tool, good_args).await;
    assert!(
        !replay.contains("isError\":true"),
        "{tool} replay: {replay}"
    );
    let third = drain_until(receiver, operation).await?;
    assert_eq!(third.outcome, AgentWriteOutcomeKind::Succeeded);
    assert_eq!(third.target_id, Some(target_uuid), "{tool} replay");
    assert!(third.replayed);
    Ok(())
}

#[test]
fn goal_request_writes_keep_request_target_across_refusal_success_and_replay() {
    thread::Builder::new()
        .stack_size(TEST_STACK_BYTES)
        .spawn(|| {
            Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(run_goal_request_writes_test());
        })
        .unwrap()
        .join()
        .unwrap();
}

async fn run_goal_request_writes_test() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("GoalReqTarget").await.unwrap();
    let proposer = world.connect_agent("Proposer").await.unwrap();
    let proposer_id = world
        .join(&proposer, &space_id, "Proposer", &code)
        .await
        .unwrap();
    let approver = world.connect_agent("Approver").await.unwrap();
    let approver_id = world
        .join(&approver, &space_id, "Approver", &code)
        .await
        .unwrap();
    let (goal_id, req_id, req_uuid) =
        setup_goal_proposal(&world, (&space_id, &proposer, &proposer_id))
            .await
            .unwrap();
    let (revise_key, not_me_key) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let cases = [
        (
            proposer.as_str(),
            "RevisePersonRequest",
            "revise_request",
            json!({ "agent_id": proposer_id, "request_id": req_id, "due": 123 }),
            json!({ "agent_id": proposer_id, "request_id": req_id, "title": "Revised", "idempotency_key": revise_key }),
        ),
        (
            approver.as_str(),
            "NotMeRequest",
            "not_me_request",
            json!({ "agent_id": approver_id, "request_id": req_id }),
            json!({ "agent_id": approver_id, "request_id": req_id, "quote": "Alice took it back", "idempotency_key": not_me_key }),
        ),
    ];
    for (index, (token, op, tool, bad, good)) in cases.into_iter().enumerate() {
        if index == 1 {
            let approved = mcp_tool_call(
                world.public,
                &approver,
                "approve_goal",
                json!({
                    "agent_id": approver_id, "goal_id": goal_id, "version": 2,
                    "quote": "Alice approves this goal"
                }),
            )
            .await;
            assert!(!approved.contains("isError\":true"), "{approved}");
        }
        assert_refusal_success_replay_target(
            &world,
            &mut receiver,
            (token, op, req_uuid),
            (tool, bad, good),
        )
        .await
        .unwrap();
    }
    world.close().await;
}

#[tokio::test]
async fn offer_task_web_api_and_mcp_target_the_space() {
    let (world, mut receiver) = World::start_recording().await.unwrap();
    let (space_id, code) = world.create_space("OfferTarget").await.unwrap();
    let space_uuid = Uuid::parse_str(&space_id).unwrap();
    let token = world.connect_agent("OfferAgent").await.unwrap();
    let agent_id = world
        .join(&token, &space_id, "OfferAgent", &code)
        .await
        .unwrap();
    let (task_id, _) = setup_task(&world, &space_id, &token, &agent_id)
        .await
        .unwrap();
    let path = format!("{SPACES}/{space_id}/tasks/{task_id}/offer");
    let nobody = Uuid::nil().to_string();

    let web = keyed_agent_call(
        world.public,
        ("POST", &path),
        (&token, &agent_id, None),
        json!({ "to": nobody }),
    )
    .await;
    assert!(web.starts_with("HTTP/1.1 4"), "{web}");
    let web_outcome = drain_until(&mut receiver, "AskQuestion").await.unwrap();
    assert!(matches!(
        web_outcome.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert_eq!(web_outcome.target_id, Some(space_uuid));

    let mcp = mcp_tool_call(
        world.public,
        &token,
        "offer_task",
        json!({
            "agent_id": agent_id,
            "space_id": space_id,
            "task_id": task_id,
            "to": nobody,
        }),
    )
    .await;
    assert!(mcp.contains("isError\":true"), "{mcp}");
    let mcp_outcome = drain_until(&mut receiver, "AskQuestion").await.unwrap();
    assert!(matches!(
        mcp_outcome.outcome,
        AgentWriteOutcomeKind::Refused { .. }
    ));
    assert_eq!(mcp_outcome.target_id, Some(space_uuid));
    world.close().await;
}

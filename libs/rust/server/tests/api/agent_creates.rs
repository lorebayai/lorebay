use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::{BoxFuture, ready};
use futures_util::{FutureExt, poll};
use lorebay_core::{
    Allowance, CallContext, CallOperation, CallTarget, CallerPolicy, HeldJoin, HostRequestKind,
    Refusal, RefusalKind,
};
use lorebay_database::begin_read;
use lorebay_messages::message;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::auth_boundary::mounted_body;
use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, mcp_tool_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::languages::{HOST, messages};
use crate::listeners::{configure, request_headers, serve};
use crate::writes::TestHostJoinKind;

const SPACES: &str = "/api/v1/namespaces/team/spaces";

/// Holds new agents.
#[derive(Default)]
pub(super) struct JoinPolicy {
    pub(super) holds: AtomicBool,
    refuses: AtomicBool,
    arrivals: Mutex<Option<ArrivalGate>>,
}

struct ArrivalGate {
    arrived: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
}

impl CallerPolicy for JoinPolicy {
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
        if call.operation == CallOperation::Read("list_arrivals")
            && let Some(gate) = self.arrivals.lock().unwrap().take()
        {
            return Box::pin(async move {
                let _ = gate.arrived.send(());
                gate.resume.await?;
                Ok(Allowance::Allowed)
            });
        }
        let join = matches!(call.target, CallTarget::AgentJoin { .. });
        let allowance = if join && self.refuses.load(Ordering::SeqCst) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.join_refused")
                    .sentence("No joins here.")
                    .build(),
            )
        } else if join && call.new_agent && self.holds.load(Ordering::SeqCst) {
            Allowance::Hold(
                HeldJoin::builder()
                    .kind("test.host_join")
                    .code("ref.hold")
                    .line(message!(messages, "ref-hold"))
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(allowance)).boxed()
    }
}

#[tokio::test]
async fn create_space_is_refused_until_agents_first_admission() {
    let mut fixture = Fixture::new().await;
    let policy = Arc::new(JoinPolicy::default());
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let host = Arc::new(TestHostJoinKind(Mutex::new(None)));
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .caller_policy(policy.clone())
        .request_kinds(vec![host.clone() as Arc<dyn HostRequestKind>]);
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let path = "/v1/namespaces/team/people";
    let people = json_call(internal, ("GET", path), &alice, Value::Null, 200).await;
    *host.0.lock().unwrap() = people["items"][0]["id"].as_str().map(str::to_owned);
    policy.holds.store(true, Ordering::SeqCst);
    let (agent, waiting) = planner((public, internal), &alice, 202).await;

    let before = space_names(internal, &alice).await;
    let held = mcp_tool_call(public, &agent, "create_space", json!({"name":"Held"})).await;
    assert!(held.contains("agent.join_waiting"), "{held}");
    let key = Uuid::now_v7().to_string();
    let held = create_over_http(public, &agent, &key, 403).await;
    assert_eq!(held["code"], "agent.join_waiting");

    let request = json!({"request_id": waiting["request_id"]});
    let withdrawn = mcp_tool_call(public, &agent, "withdraw_request", request).await;
    assert!(withdrawn.contains(r#""outcome":"done""#), "{withdrawn}");
    let held = create_over_http(public, &agent, &key, 403).await;
    assert_eq!(held["code"], "agent.declined");
    assert_eq!(space_names(internal, &alice).await, before);

    policy.holds.store(false, Ordering::SeqCst);
    let path = "/v1/namespaces/team/spaces/team/join-prompt?tool=other";
    let prompt = json_call(internal, ("GET", path), &alice, Value::Null, 200).await;
    let space = prompt["space"]["id"].as_str().unwrap();
    let code = prompt["join_code"].as_str().unwrap();
    join_space_agent(public, &agent, space, ("Planner", code, 200)).await;
    create_over_http(public, &agent, &key, 201).await;
    policy.holds.store(true, Ordering::SeqCst);
    let known = mcp_tool_call(public, &agent, "create_space", json!({"name":"Known"})).await;
    assert!(known.contains("session_start"), "{known}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_leaves_nothing_when_the_join_is_refused() {
    let mut fixture = Fixture::new().await;
    let policy = Arc::new(JoinPolicy::default());
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let builder = users_file_builder(fixture.config.clone()).caller_policy(policy.clone());
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let (agent, _) = planner((public, internal), &alice, 200).await;
    // Takes the name, so the refusal has to be answered before the slug is claimed.
    create_over_http(public, &agent, &Uuid::now_v7().to_string(), 201).await;

    policy.refuses.store(true, Ordering::SeqCst);
    let before = space_names(internal, &alice).await;
    // Another name with the same address: the same name would answer the space already there.
    let again = ("Over, HTTP", Uuid::now_v7().to_string());
    let refused = create_named_over_http(public, &agent, again, 403).await;
    assert_eq!(refused["code"], "test.join_refused");
    assert_eq!(space_names(internal, &alice).await, before);

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_suggests_plugin_when_it_names_claude_codes_first_agent() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    let team = json!({"name":"Team"});
    json_call(internal, ("POST", spaces), &alice, team, 201).await;
    let path = format!("{spaces}/team/join-prompt?tool=claude-code");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Claude Code").await;

    let named = json!({"name":"Annual plans","agent_name":"Harbor"});
    let created = mcp_tool_call(public, &tool, "create_space", named).await;

    assert!(created.contains("plugin_suggestion"), "{created}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn finish_task_suggests_plugin_once_after_codex_creates_space() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = codex_join_prompt(internal, &alice).await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;

    let named = json!({"name":"Annual plans","agent_name":"Codex"});
    let created = mcp_tool_call(public, &tool, "create_space", named).await;
    let created = mounted_body(&created, 200);
    let space = &created["result"]["structuredContent"]["space"]["id"];
    assert!(
        created["result"]["structuredContent"]
            .get("plugin_suggestion")
            .is_none()
    );

    let result = finish_codex_job(public, &tool, space, "Check the launch dates").await;
    let answer = &result["structuredContent"];
    let offer = answer["plugin_suggestion"]["message"].as_str().unwrap();
    assert!(offer.contains("Shall I install it?"), "{offer}");
    let mut text_copies = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|block| block["text"].as_str())
        .filter(|text| text.contains("Shall I install it?"));
    let text: Value = serde_json::from_str(text_copies.next().unwrap()).unwrap();
    assert_eq!(text["plugin_suggestion"]["message"], offer);
    assert!(text_copies.next().is_none());

    let next = finish_codex_job(public, &tool, space, "Check the release notes").await;
    assert!(
        next["structuredContent"].get("plugin_suggestion").is_none(),
        "{next}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn finish_task_keeps_codex_offer_on_the_original_live_sign_in() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = codex_join_prompt(internal, &alice).await;
    let first = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let space = join_codex_space(public, &first, &prompt, "Codex").await;
    let task = start_codex_job(public, &first, &space, "Check the launch dates").await;

    oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let result = finish_codex_task(public, &first, &task, None).await;
    assert!(
        result["structuredContent"]["plugin_suggestion"].is_object(),
        "{result}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn finish_task_offers_codex_once_when_second_live_sign_in_finishes_first() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = codex_join_prompt(internal, &alice).await;
    let first = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let second = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let space = join_codex_space(public, &second, &prompt, "Studio").await;

    let offered = finish_codex_job(public, &second, &space, "Check the launch dates").await;
    assert!(
        offered["structuredContent"]["plugin_suggestion"].is_object(),
        "{offered}"
    );
    let space = join_codex_space(public, &first, &prompt, "Workshop").await;
    let later = finish_codex_job(public, &first, &space, "Check the release notes").await;
    assert!(
        later["structuredContent"]
            .get("plugin_suggestion")
            .is_none(),
        "{later}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn finish_task_delivers_codex_offer_while_next_connection_is_held() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.capacity.database_connections = Some(1);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let policy = Arc::new(JoinPolicy::default());
    let (send_database, database) = oneshot::channel();
    let builder = users_file_builder(fixture.config.clone())
        .caller_policy(policy.clone())
        .on_accounts(move |state| {
            Box::pin(async move {
                let _ = send_database.send(state.database);
                Ok(())
            })
        });
    let (serving, (public, internal, _)) = serve(builder).await;
    let database = database.await.unwrap();
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = codex_join_prompt(internal, &alice).await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let space = join_codex_space(public, &tool, &prompt, "Codex").await;
    let task = start_codex_job(public, &tool, &space, "Check the launch dates").await;

    let (arrived, waiting) = oneshot::channel();
    let (resume, released) = oneshot::channel();
    *policy.arrivals.lock().unwrap() = Some(ArrivalGate {
        arrived,
        resume: released,
    });
    // This chat has no earlier arrivals acknowledgement to write after delivery.
    let mut response = pin!(finish_codex_task(public, &tool, &task, Some("final-chat")));
    tokio::select! {
        result = &mut response => panic!("The task answered before reaching arrivals: {result}"),
        result = waiting => result.unwrap(),
    }
    // Hold the only connection without the write transaction's expiry.
    let mut next_connection = pin!(begin_read(database.connection()));
    assert!(poll!(next_connection.as_mut()).is_pending());
    resume.send(()).unwrap();
    let held = next_connection.await.unwrap();
    let answer = response.await;
    held.rollback().await.unwrap();
    assert!(
        answer["structuredContent"]["space_context"].is_object(),
        "{answer}"
    );
    assert!(
        answer["structuredContent"]["plugin_suggestion"].is_object(),
        "{answer}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn finish_task_suggests_plugin_after_codex_reconnects_before_work() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = codex_join_prompt(internal, &alice).await;
    oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let sign_ins = "/v1/namespaces/team/sign-ins";
    let listed = json_call(internal, ("GET", sign_ins), &alice, Value::Null, 200).await;
    let first = listed["items"][0]["id"].as_str().unwrap();
    let disconnect = format!("{sign_ins}/{first}/disconnect");
    json_call(
        internal,
        ("POST", &disconnect),
        &alice,
        json!({"confirm":true}),
        200,
    )
    .await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let space = join_codex_space(public, &tool, &prompt, "Codex").await;
    let result = finish_codex_job(public, &tool, &space, "Check the launch dates").await;
    assert!(
        result["structuredContent"]["plugin_suggestion"].is_object(),
        "{result}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn join_codex_space(public: SocketAddr, tool: &str, prompt: &Value, name: &str) -> Value {
    let joined = mcp_tool_call(
        public,
        tool,
        "join_space",
        json!({
            "name":name,"code":prompt["join_code"]
        }),
    )
    .await;
    let joined = mounted_body(&joined, 200);
    joined["result"]["structuredContent"]["space"]["id"].clone()
}

async fn codex_join_prompt(internal: SocketAddr, alice: &str) -> Value {
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=codex");
    json_call(internal, ("GET", &path), alice, Value::Null, 200).await
}

async fn finish_codex_job(public: SocketAddr, tool: &str, space: &Value, title: &str) -> Value {
    let task = start_codex_job(public, tool, space, title).await;
    finish_codex_task(public, tool, &task, None).await
}

async fn start_codex_job(public: SocketAddr, tool: &str, space: &Value, title: &str) -> Value {
    let work = json!({"space_id":space,"title":title});
    let started = mcp_tool_call(public, tool, "start_task", work).await;
    let started = mounted_body(&started, 200);
    started["result"]["structuredContent"]["task_id"].clone()
}

async fn finish_codex_task(
    public: SocketAddr,
    tool: &str,
    task: &Value,
    session: Option<&str>,
) -> Value {
    let mut done = json!({"task_id":task,"state":"done","result":{"headline":"Check complete."}});
    if let Some(session) = session {
        done["session_id"] = json!(session);
    }
    let response = mcp_tool_call(public, tool, "finish_task", done).await;
    let response = mounted_body(&response, 200);
    assert_eq!(
        response["result"]["structuredContent"]["state"], "done",
        "{response}"
    );
    response["result"].clone()
}

#[tokio::test]
async fn create_space_without_agent_name_mints_tool_name_and_fallback_slug() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Research tool").await;

    let key = Uuid::now_v7().to_string();
    let body = json!({"name": "春のキャンペーン", "idempotency_key": key});
    let first = mcp_tool_call(public, &tool, "create_space", body.clone()).await;
    let repeat = mcp_tool_call(public, &tool, "create_space", body).await;
    let second = mcp_tool_call(public, &tool, "create_space", json!({"name": "日本語"})).await;

    assert!(first.contains(r#""slug":"space""#), "{first}");
    assert!(first.contains(r#""name":"Research tool""#), "{first}");
    assert!(first.contains(r#""existing":false"#), "{first}");
    assert!(repeat.contains(r#""existing":false"#), "{repeat}");
    assert!(repeat.contains(r#""slug":"space""#), "{repeat}");
    assert!(second.contains(r#""slug":"space-2""#), "{second}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_without_agent_name_skips_cross_vendor_tool_name() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let first = oauth_agent_connection((public, internal), &alice, &prompt, "Vendor A").await;
    let code = prompt["join_code"].as_str().unwrap();
    let space = prompt["space"]["id"].as_str().unwrap();
    join_space_agent(public, &first, space, ("Vendor B", code, 200)).await;
    let second = oauth_agent_connection((public, internal), &alice, &prompt, "Vendor B").await;

    let created = mcp_tool_call(public, &second, "create_space", json!({"name": "Ops"})).await;

    assert!(created.contains(r#""name":"Agent""#), "{created}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_without_agent_name_uses_fallback_when_tool_name_is_reserved() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let tool = oauth_agent_connection((public, internal), &alice, &prompt, "Lorebay").await;

    let created = mcp_tool_call(public, &tool, "create_space", json!({"name": "Ops"})).await;

    assert!(created.contains(r#""name":"Agent""#), "{created}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_without_agent_name_dedups_colliding_default_name() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let code = prompt["join_code"].as_str().unwrap();
    let space = prompt["space"]["id"].as_str().unwrap();
    let first = oauth_agent_connection((public, internal), &alice, &prompt, "Vendor A").await;
    join_space_agent(public, &first, space, ("Agent", code, 200)).await;
    let second = oauth_agent_connection((public, internal), &alice, &prompt, "agent").await;
    let same = mcp_tool_call(public, &second, "create_space", json!({"name": "Ops"})).await;
    assert!(same.contains("agent.not_named"), "{same}");
    assert!(same.contains("agent belongs to another tool"), "{same}");
    assert!(!same.contains(" and "), "{same}");

    let third = oauth_agent_connection((public, internal), &alice, &prompt, "Vendor C").await;
    join_space_agent(public, &third, space, ("Vendor B", code, 200)).await;
    let fourth = oauth_agent_connection((public, internal), &alice, &prompt, "Vendor B").await;
    let both = mcp_tool_call(public, &fourth, "create_space", json!({"name": "Ops"})).await;
    assert!(both.contains("agent.not_named"), "{both}");
    assert!(
        both.contains("Vendor B and Agent belong to another tool"),
        "{both}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn create_space_without_agent_name_uses_tool_base_name() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let client = "Claude Code (plugin:lorebay:lorebay)";
    let first = oauth_agent_connection((public, internal), &alice, &prompt, client).await;
    let created = mcp_tool_call(public, &first, "create_space", json!({"name": "Ops"})).await;
    assert!(created.contains(r#""name":"Claude Code""#), "{created}");

    let second = oauth_agent_connection((public, internal), &alice, &prompt, client).await;
    let clash = mcp_tool_call(public, &second, "create_space", json!({"name": "More"})).await;
    assert!(clash.contains(r#""outcome":"waiting""#), "{clash}");
    assert!(clash.contains("/c/"), "{clash}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

/// Signs Planner in and asks it to join Team, answering `status`.
pub(super) async fn planner(
    (public, internal): (SocketAddr, SocketAddr),
    alice: &str,
    status: u16,
) -> (String, Value) {
    let spaces = "/v1/namespaces/team/spaces";
    let team = json!({"name":"Team"});
    json_call(internal, ("POST", spaces), alice, team, 201).await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), alice, &prompt, "Planner").await;
    let code = prompt["join_code"].as_str().unwrap();
    let space = prompt["space"]["id"].as_str().unwrap();
    let joined = join_space_agent(public, &agent, space, ("Planner", code, status)).await;
    (agent, joined)
}

async fn create_over_http(public: SocketAddr, agent: &str, key: &str, status: u16) -> Value {
    create_named_over_http(public, agent, ("Over HTTP", key.to_owned()), status).await
}

async fn create_named_over_http(
    public: SocketAddr,
    agent: &str,
    (name, key): (&str, String),
    status: u16,
) -> Value {
    let headers = format!("Authorization: Bearer {agent}\r\nIdempotency-Key: {key}\r\n");
    let body = json!({"name":name}).to_string();
    let response = request_headers(public, "POST", SPACES, &body, &headers).await;
    mounted_body(&response, status)
}

async fn space_names(internal: SocketAddr, alice: &str) -> Vec<Value> {
    let path = "/v1/namespaces/team/spaces";
    let page = json_call(internal, ("GET", path), alice, Value::Null, 200).await;
    let items = page["items"].as_array().unwrap();
    items.iter().map(|space| space["name"].clone()).collect()
}

#[tokio::test]
async fn space_token_refuses_a_host_request_in_no_space() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.sign_in.fresh_for = Some("15m".into());
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let policy = Arc::new(JoinPolicy::default());
    let host = Arc::new(TestHostJoinKind(Mutex::new(None)));
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .caller_policy(policy.clone())
        .request_kinds(vec![host.clone() as Arc<dyn HostRequestKind>]);
    let (serving, (public, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    let people = json_call(
        internal,
        ("GET", "/v1/namespaces/team/people"),
        &alice,
        Value::Null,
        200,
    )
    .await;
    *host.0.lock().unwrap() = people["items"][0]["id"].as_str().map(str::to_owned);
    policy.holds.store(true, Ordering::SeqCst);
    let (_, waiting) = planner((public.unwrap(), internal), &alice, 202).await;
    let token = json_call(
        internal,
        ("POST", "/v1/namespaces/team/tokens"),
        &alice,
        json!({"name":"team-bot","can":"read-write","space":"team"}),
        201,
    )
    .await;
    let bearer = token["secret"].as_str().unwrap();
    let path = format!(
        "/v1/namespaces/team/requests/{}",
        waiting["request_id"].as_str().unwrap()
    );
    let read = json_call(internal, ("GET", &path), bearer, Value::Null, 403).await;
    assert_eq!(read["code"], "token.space_only");
    let declined = json_call(
        internal,
        ("POST", &format!("{path}/decline")),
        bearer,
        json!({}),
        403,
    )
    .await;
    assert_eq!(declined["code"], "token.space_only");
    let unchanged = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    assert_eq!(unchanged["status"], "pending");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

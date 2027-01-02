use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    Allowance, CallContext, CallTarget, CallerPolicy, HeldJoin, HostRequestKind, Refusal,
    RefusalKind,
};
use lorebay_messages::message;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_boundary::{CREDENTIAL_REDIRECT, mounted_body};
use crate::helpers::{
    Fixture, browser_session, consent_oauth_code, exchange_oauth_code, join_space_agent, json_call,
    mcp_tool_call, oauth_agent_connection, users_file_builder, verbatim, write_users_file,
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
        let join = matches!(call.target, CallTarget::AgentJoin { .. });
        let allowance = if join && self.refuses.load(Ordering::SeqCst) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.join_refused")
                    .sentence(verbatim("No joins here."))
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

    let space = prompt["space"]["id"].as_str().unwrap();
    let code = prompt["join_code"].as_str().unwrap();
    for name in ["Codex", "Agent"] {
        let holder = declared_tool((public, internal), &alice, &prompt, "claude-code").await;
        join_space_agent(public, &holder, space, (name, code, 200)).await;
    }
    let codex = declared_tool((public, internal), &alice, &prompt, "codex").await;
    let before = space_names(internal, &alice).await;
    let blocked = mcp_refusal(public, &codex, json!({"name": "Blocked"})).await;
    let expected = "Codex is alice's Claude agent and Agent is alice's Claude agent; create the space again with another agent_name for this Codex agent.";
    assert_eq!(blocked["code"], "agent.not_named");
    assert_eq!(blocked["detail"], expected);
    assert_eq!(space_names(internal, &alice).await, before);

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn name_conflict_identifies_own_agent_and_tools() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    let team = json!({"name": "Team"});
    json_call(internal, ("POST", spaces), &alice, team, 201).await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let space = prompt["space"]["id"].as_str().unwrap();
    let code = prompt["join_code"].as_str().unwrap();
    let claude = declared_tool((public, internal), &alice, &prompt, "claude-code").await;
    join_space_agent(public, &claude, space, ("Harbor", code, 200)).await;
    let codex = declared_tool((public, internal), &alice, &prompt, "codex").await;

    let refused = join_space_agent(public, &codex, space, ("harbor", code, 409)).await;
    let expected = "Harbor is alice's Claude agent; choose another name for this Codex agent.";
    assert_eq!(refused["code"], "agent.name_other_vendor");
    assert_eq!(refused["detail"], expected);

    let before = space_names(internal, &alice).await;
    let args = json!({"name": "Plans", "agent_name": "harbor"});
    let mcp = mcp_refusal(public, &codex, args).await;
    assert_eq!(mcp["code"], "agent.name_other_vendor");
    assert_eq!(mcp["detail"], expected);
    assert_eq!(space_names(internal, &alice).await, before);

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn mcp_refusal(public: SocketAddr, token: &str, args: Value) -> Value {
    let res = mcp_tool_call(public, token, "create_space", args).await;
    mounted_body(&res, 200)["result"]["structuredContent"].clone()
}

async fn declared_tool(
    (public, internal): (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    software_id: &str,
) -> String {
    let body = json!({"client_name": software_id, "software_id": software_id, "redirect_uris": [CREDENTIAL_REDIRECT], "token_endpoint_auth_method": "none"});
    let reg = json_call(public, ("POST", "/api/oauth/register"), "", body, 201).await;
    let client = reg["client_id"].as_str().unwrap();
    let resource = prompt["mcp_address"].as_str().unwrap();
    let code = consent_oauth_code(internal, person, client, resource, false).await;
    exchange_oauth_code(public, client, &code).await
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

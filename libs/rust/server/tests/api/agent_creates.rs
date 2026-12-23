use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    Allowance, CallContext, CallTarget, CallerPolicy, HeldJoin, Refusal, RefusalKind,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_boundary::mounted_body;
use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, mcp_tool_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, request_headers, serve};

const SPACES: &str = "/api/v1/namespaces/team/spaces";

/// Holds new agents, and every agent while a request is open.
#[derive(Default)]
struct JoinPolicy {
    holds: AtomicBool,
    request_open: AtomicBool,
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
                    .sentence("No joins here.")
                    .build(),
            )
        } else if join
            && self.holds.load(Ordering::SeqCst)
            && (call.new_agent || self.request_open.load(Ordering::SeqCst))
        {
            Allowance::Hold(
                HeldJoin::builder()
                    .kind("test_held")
                    .line("Agent waits for host verification.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(allowance)).boxed()
    }
}

#[tokio::test]
async fn create_space_is_refused_when_the_agents_join_would_be_held() {
    let mut fixture = Fixture::new().await;
    let policy = Arc::new(JoinPolicy::default());
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let builder = users_file_builder(fixture.config.clone()).caller_policy(policy.clone());
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.unwrap();
    let (alice, agent) = admitted_agent((public, internal)).await;

    policy.holds.store(true, Ordering::SeqCst);
    let known = mcp_tool_call(public, &agent, "create_space", json!({"name":"Known"})).await;
    assert!(known.contains("session_start"), "{known}");

    policy.request_open.store(true, Ordering::SeqCst);
    let before = space_names(internal, &alice).await;
    let held = mcp_tool_call(public, &agent, "create_space", json!({"name":"Held"})).await;
    assert!(held.contains("agent.join_waiting"), "{held}");
    let key = Uuid::now_v7().to_string();
    let held = create_over_http(public, &agent, &key, 403).await;
    assert_eq!(held["code"], "agent.join_waiting");
    assert_eq!(space_names(internal, &alice).await, before);

    policy.request_open.store(false, Ordering::SeqCst);
    create_over_http(public, &agent, &key, 201).await;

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
    let (alice, agent) = admitted_agent((public, internal)).await;

    policy.refuses.store(true, Ordering::SeqCst);
    let before = space_names(internal, &alice).await;
    let refused = create_over_http(public, &agent, &Uuid::now_v7().to_string(), 403).await;
    assert_eq!(refused["code"], "test.join_refused");
    assert_eq!(space_names(internal, &alice).await, before);

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn admitted_agent(
    (public, internal): (std::net::SocketAddr, std::net::SocketAddr),
) -> (String, String) {
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    let team = json!({"name":"Team"});
    json_call(internal, ("POST", spaces), &alice, team, 201).await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), &alice, &prompt, "Planner").await;
    let code = prompt["join_code"].as_str().unwrap();
    let space = prompt["space"]["id"].as_str().unwrap();
    join_space_agent(public, &agent, space, ("Planner", code, 200)).await;
    (alice, agent)
}

async fn create_over_http(
    public: std::net::SocketAddr,
    agent: &str,
    key: &str,
    status: u16,
) -> Value {
    let headers = format!("Authorization: Bearer {agent}\r\nIdempotency-Key: {key}\r\n");
    let body = json!({"name":"Over HTTP"}).to_string();
    let response = request_headers(public, "POST", SPACES, &body, &headers).await;
    mounted_body(&response, status)
}

async fn space_names(internal: std::net::SocketAddr, alice: &str) -> Vec<Value> {
    let path = "/v1/namespaces/team/spaces";
    let page = json_call(internal, ("GET", path), alice, Value::Null, 200).await;
    let items = page["items"].as_array().unwrap();
    items.iter().map(|space| space["name"].clone()).collect()
}

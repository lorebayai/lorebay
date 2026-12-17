use std::mem::take;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    ActorChannel, Caller, ChangeConsumer, Event, LibraryState, PageOptions, Refusal, RefusalKind,
    ServerWordPlace, ServerWords, list_spaces,
};
use lorebay_mcp::{McpTool, McpToolFailure};
use lorebay_web_api::WebApiState;
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use super::{browser_session, connection, join, join_body, json_call};
use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{Fixture, sign_in_config, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};
use crate::writes::{TestCallerPolicy, expect_json, signed_in_server};

mod entitlements;
use entitlements::ConfirmedCreate;

#[derive(Default)]
struct EventRecorder(Mutex<Vec<Event>>);

impl EventRecorder {
    fn take(&self) -> Vec<Event> {
        take(&mut *self.0.lock().unwrap())
    }
}

impl ChangeConsumer for EventRecorder {
    fn name(&self) -> &str {
        "words_event_recorder"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        let result = self
            .0
            .lock()
            .map(|mut recorded| recorded.extend_from_slice(events))
            .map_err(|error| anyhow::anyhow!("{error}"));
        Box::pin(ready(result))
    }
}

#[tokio::test]
async fn server_words_replace_agent_instructions_and_can_suppress_them() {
    for empty in [false, true] {
        word_case(empty).await;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one configured-host flow through all five word places"
)]
async fn word_case(empty: bool) {
    let mut fixture = Fixture::new().await;
    drop(signed_in_server(&mut fixture).await);
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    configure(&mut fixture.config);
    let library = Arc::new(OnceLock::new());
    let startup_library = library.clone();
    let spaces_library = library.clone();
    let policy = Arc::new(TestCallerPolicy::default());
    let entitlements = Arc::new(ConfirmedCreate::default());
    let recorder = Arc::new(EventRecorder::default());
    let fail_extension_timeout = Arc::new(AtomicBool::new(false));
    let (serving, (public, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .server_words(words(empty))
            .caller_policy(policy.clone())
            .entitlements(entitlements.clone())
            .on_change(vec![recorder.clone()])
            .mcp_tools(vec![spaces_tool(
                spaces_library,
                fail_extension_timeout.clone(),
            )])
            .initialize(move |state| {
                startup_library
                    .set(state.library().clone())
                    .map_err(|_| anyhow::anyhow!("library already set"))
            }),
    )
    .await;
    let addresses = (public.unwrap(), internal);
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Words"}),
        201,
    )
    .await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/join-prompt?tool=claude-app",
        space["slug"].as_str().unwrap()
    );
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let step = prompt["connect_step"].as_str().unwrap();
    assert_eq!(step.contains("host connect"), !empty);
    assert!(!step.contains("internet over HTTPS"));
    assert_eq!(step, step.trim_end());
    let zero = connection(addresses, &alice, &prompt, "Empty tool").await;
    let token = connection(addresses, &alice, &prompt, "One tool").await;
    let first = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/session-start"),
        &token,
        Value::Null,
        200,
    )
    .await;
    assert_word(&first["next_step"], empty, "host first alice true");
    let joined = join(addresses.0, &token, &prompt, "Alpha", 200).await;
    let id = joined["agent"]["id"].as_str().unwrap();
    request_waiting_override(addresses.0, (&alice, &token), empty).await;
    assert_ext_timeout(addresses.0, &token, &fail_extension_timeout, None).await;
    control_refusals(addresses, (&alice, &bob), (&prompt, id), empty).await;
    no_space_calls(addresses, (&alice, &token), (&prompt, id), empty).await;
    confirmed_refusals(
        addresses.0,
        (&alice, &token),
        (&policy, &entitlements),
        empty,
    )
    .await;
    join(addresses.0, &token, &prompt, "Alpha", 200).await;
    remove(addresses.0, &alice, &prompt, id).await;
    let notice = "alice disconnected Alpha from Words. To come back, paste its join prompt again.";
    assert_ext_timeout(addresses.0, &token, &fail_extension_timeout, Some(notice)).await;
    allowed_departures(addresses, (&alice, &token), (&prompt, id)).await;
    let (multi, beta_id, gamma_id) =
        two_agents(addresses, &alice, &prompt, "Many tool", ("Beta", "Gamma")).await;
    let second =
        assert_narrow_own_status(addresses, &alice, &prompt, (&beta_id, &gamma_id), &recorder)
            .await;
    create_selected_space(addresses.0, &multi, &beta_id, &gamma_id).await;
    assert_agent_scoped_create_replay(addresses.0, &multi, &second, &beta_id, &gamma_id).await;
    let (partial, delta_id, _) = two_agents(
        addresses,
        &alice,
        &prompt,
        "Partial tool",
        ("Delta", "Epsilon"),
    )
    .await;
    json_call(
        addresses.0,
        (
            "POST",
            &format!("/api/v1/namespaces/team/agents/{delta_id}/disconnect"),
        ),
        &alice,
        json!({"confirm":true}),
        200,
    )
    .await;
    if !empty {
        let lib = library.get().unwrap();
        assert_mcp_event_channels(addresses, &alice, &prompt, &recorder).await;
        assert_sponsor_removal_on_rejoin(addresses, &alice, &bob, &prompt).await;
        if fixture.postgres.is_some() {
            assert_select_and_create_races(addresses, &alice, &prompt, &policy).await;
        }
        assert_create_past_page_one(addresses.0, lib, &alice, &token).await;
    }
    serving.abort();
    let _ = serving.await;
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "departed-users.json",
        &["bob", "carol"],
    ));
    let router = users_file_builder(fixture.config.clone())
        .server_words(words(empty))
        .build()
        .await
        .unwrap();
    for (token, names) in [
        (&zero, "This tool"),
        (&token, "Alpha"),
        (&multi, "Beta and Gamma"),
        (&partial, "Epsilon"),
    ] {
        org_departure(&router, token, names, empty).await;
    }
    fixture.close().await;
}

fn words(empty: bool) -> ServerWords {
    ServerWords::default()
        .entry(ServerWordPlace::RequestWaiting, move |input| {
            (!empty).then(|| format!("host waiting {} {}", input.destination, input.request_id))
        })
        .entry(ServerWordPlace::FirstSpaceNextStep, move |input| {
            (!empty).then(|| {
                format!(
                    "host first {} {}",
                    input.sponsor, input.sponsor_can_create_spaces
                )
            })
        })
        .entry(ServerWordPlace::AgentNoSpace, move |input| {
            (!empty).then(|| format!("host no space {} {}", input.agent, input.sponsor))
        })
        .entry(ServerWordPlace::JoinPromptConnectLine, move |input| {
            (!empty).then(|| format!("host connect {} {}", input.tool, input.host))
        })
        .entry(ServerWordPlace::SponsorOnlyAgentControl, move |input| {
            (!empty).then(|| format!("host control {} {}", input.action, input.sponsor))
        })
        .entry(ServerWordPlace::DepartedSponsorBringBack, move |input| {
            (!empty).then(|| format!("host bring back {} to {}", input.sponsor, input.tenant))
        })
}

fn assert_word(value: &Value, empty: bool, expected: &str) {
    assert_eq!(value.as_str().unwrap(), if empty { "" } else { expected });
}

async fn control_refusals(
    addresses: (SocketAddr, SocketAddr),
    (alice, bob): (&str, &str),
    (prompt, id): (&Value, &str),
    empty: bool,
) {
    assert_hidden_sponsor(addresses.0, bob, prompt, id).await;
    let path = format!("/api/v1/namespaces/team/agents/{id}/disconnect");
    for bearer in [bob, alice] {
        let refusal = json_call(
            addresses.0,
            ("POST", &path),
            bearer,
            json!({"confirm":true, "sponsor":"alice"}),
            403,
        )
        .await;
        assert_eq!(refusal["code"], "access.role_not_allowed");
        assert_word(&refusal["detail"], empty, "host control disconnect alice");
    }
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}/agents/{id}",
        prompt["space"]["id"].as_str().unwrap()
    );
    let refusal = json_call(
        addresses.0,
        ("DELETE", &path),
        bob,
        json!({"confirm":true, "sponsor":"alice"}),
        403,
    )
    .await;
    assert_eq!(refusal["code"], "access.role_not_allowed");
    assert_word(&refusal["detail"], empty, "host control remove alice");
    let preview = json_call(
        addresses.0,
        ("DELETE", &path),
        alice,
        json!({"sponsor":"alice"}),
        403,
    )
    .await;
    assert_eq!(preview["code"], "access.role_not_allowed");
    assert_word(&preview["detail"], empty, "host control remove alice");
}

async fn assert_hidden_sponsor(public: SocketAddr, token: &str, prompt: &Value, id: &str) {
    for (method, path) in [
        (
            "POST",
            format!("/api/v1/namespaces/team/agents/{id}/disconnect"),
        ),
        (
            "DELETE",
            format!(
                "/api/v1/namespaces/team/spaces/{}/agents/{id}",
                prompt["space"]["id"].as_str().unwrap()
            ),
        ),
    ] {
        let error = json_call(
            public,
            (method, &path),
            token,
            json!({"confirm":true, "sponsor":"carol"}),
            404,
        )
        .await;
        assert_eq!(error["code"], "not_found.generic");
        let detail = error["detail"].as_str().unwrap();
        for private in ["alice", "Alpha", prompt["space"]["name"].as_str().unwrap()] {
            assert!(!detail.contains(private), "{error}");
        }
    }
}

async fn remove(public: SocketAddr, person: &str, prompt: &Value, id: &str) {
    json_call(
        public,
        (
            "DELETE",
            &format!(
                "/api/v1/namespaces/team/spaces/{}/agents/{id}",
                prompt["space"]["id"].as_str().unwrap()
            ),
        ),
        person,
        json!({"confirm":true}),
        200,
    )
    .await;
}

async fn no_space_calls(
    addresses: (SocketAddr, SocketAddr),
    (person, token): (&str, &str),
    (prompt, id): (&Value, &str),
    empty: bool,
) {
    remove(addresses.0, person, prompt, id).await;
    for route in ["spaces", "agents"] {
        let foreign = json_call(
            addresses.0,
            ("GET", &format!("/api/v1/namespaces/other-org/{route}")),
            token,
            Value::Null,
            404,
        )
        .await;
        assert_eq!(foreign["code"], "not_found.generic");
    }
    let start = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/session-start"),
        token,
        Value::Null,
        200,
    )
    .await;
    assert!(
        start["notice"]
            .as_str()
            .unwrap()
            .contains("disconnected Alpha")
    );
    assert_word(&start["next_step"], empty, "host first alice true");
    for _ in 0..2 {
        let refused = json_call(
            addresses.0,
            ("GET", "/api/v1/namespaces/team/spaces"),
            token,
            Value::Null,
            403,
        )
        .await;
        assert_eq!(refused["code"], "agent.no_space");
        assert_word(&refused["detail"], empty, "host no space Alpha alice");
    }
}

async fn confirmed_refusals(
    public: SocketAddr,
    (person, token): (&str, &str),
    (policy, entitlements): (&TestCallerPolicy, &ConfirmedCreate),
    empty: bool,
) {
    policy.deny_create_spaces.store(true, Ordering::SeqCst);
    let start = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/session-start"),
        token,
        Value::Null,
        200,
    )
    .await;
    assert_word(&start["next_step"], empty, "host first alice false");
    let refused = mcp(public, token, "create_space", json!({"name":"Refused"})).await;
    assert_eq!(refused["structuredContent"]["code"], "test.create_refused");
    policy.deny_create_spaces.store(false, Ordering::SeqCst);
    assert_preview_refusal(public, token, entitlements, empty).await;
    for kind in [RefusalKind::Limit, RefusalKind::Rule] {
        *entitlements.refusal.lock().unwrap() = Some(
            Refusal::builder()
                .kind(kind)
                .code("test.confirmed_refused")
                .sentence("Confirmed creation is refused.")
                .build(),
        );
        let start = json_call(
            public,
            ("GET", "/api/v1/namespaces/team/session-start"),
            token,
            Value::Null,
            200,
        )
        .await;
        assert_word(&start["next_step"], empty, "host first alice true");
        let refused = mcp(public, token, "create_space", json!({"name":"Refused"})).await;
        assert_eq!(refused["isError"], true);
        assert_eq!(
            refused["structuredContent"]["code"],
            "test.confirmed_refused"
        );
        assert_eq!(
            refused["structuredContent"]["detail"],
            "Confirmed creation is refused."
        );
    }
    *entitlements.refusal.lock().unwrap() = None;
    let spaces = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/spaces"),
        person,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(spaces["items"].as_array().unwrap().len(), 1);
}

async fn assert_preview_refusal(
    public: SocketAddr,
    token: &str,
    entitlements: &ConfirmedCreate,
    empty: bool,
) {
    *entitlements.preview_refusal.lock().unwrap() = Some(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("test.preview_refused")
            .sentence("Creation is unavailable.")
            .build(),
    );
    let start = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/session-start"),
        token,
        Value::Null,
        200,
    )
    .await;
    assert_word(&start["next_step"], empty, "host first alice false");
    *entitlements.preview_refusal.lock().unwrap() = None;
}

async fn allowed_departures(
    addresses: (SocketAddr, SocketAddr),
    (person, token): (&str, &str),
    (prompt, id): (&Value, &str),
) {
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    renamed_departure(addresses.0, token, prompt, id).await;
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    for exit_code in [3, 1] {
        let refused = json_call(
            addresses.0,
            ("GET", "/api/v1/namespaces/team/agents"),
            token,
            Value::Null,
            403,
        )
        .await;
        let expected = if exit_code == 3 {
            "agent.disconnected"
        } else {
            "agent.no_space"
        };
        assert_eq!(refused["code"], expected);
        assert_eq!(refused["exit_code"], exit_code);
    }
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    refused_join_notice(addresses.0, token, prompt).await;
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    refused_mcp_join_notice(addresses.0, token).await;
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    let host = mcp(addresses.0, token, "ref_spaces", json!({})).await;
    assert_eq!(host["structuredContent"]["code"], "agent.no_space");
    assert!(host["structuredContent"]["notice"].is_string());
    let again = mcp(addresses.0, token, "ref_spaces", json!({})).await;
    assert!(again["structuredContent"].get("notice").is_none());
    join(addresses.0, token, prompt, "Alpha", 200).await;
    remove(addresses.0, person, prompt, id).await;
    assert_get_agent_no_space_refusals(addresses.0, token, id).await;
    assert_session_start_departure_notice(addresses.0, person, token, prompt, id).await;
}

async fn assert_session_start_departure_notice(
    public: SocketAddr,
    person: &str,
    token: &str,
    prompt: &Value,
    id: &str,
) {
    let joined = join(public, token, prompt, "Alpha", 200).await;
    assert!(joined.get("notice").is_none());
    remove(public, person, prompt, id).await;
    let start = mcp(public, token, "get_session_start", json!({})).await;
    assert!(start["structuredContent"]["notice"].is_string());
    let start_again = mcp(public, token, "get_session_start", json!({})).await;
    assert!(start_again["structuredContent"].get("notice").is_none());
    let joined = join(public, token, prompt, "Alpha", 200).await;
    assert!(joined.get("notice").is_none());
    remove(public, person, prompt, id).await;
    let joined = join(public, token, prompt, "Alpha", 200).await;
    assert!(joined["notice"].is_string());
    remove(public, person, prompt, id).await;
    let created = mcp(
        public,
        token,
        "create_space",
        json!({"name":"Agent's home"}),
    )
    .await;
    assert_eq!(created["isError"], false);
    assert!(created["structuredContent"]["notice"].is_string());
    assert_eq!(created["structuredContent"]["space"]["role"], "contributor");
}

async fn assert_get_agent_no_space_refusals(public: SocketAddr, token: &str, id: &str) {
    let status_path = format!("/api/v1/namespaces/team/agents/{id}");
    let refused = json_call(public, ("GET", &status_path), token, Value::Null, 403).await;
    assert_eq!(refused["code"], "agent.disconnected");
    assert_eq!(refused["exit_code"], 3);
    let refused = json_call(public, ("GET", &status_path), token, Value::Null, 403).await;
    assert_eq!(refused["code"], "agent.no_space");
    assert_eq!(refused["exit_code"], 1);
}

async fn assert_ext_timeout(
    public: SocketAddr,
    token: &str,
    flag: &AtomicBool,
    notice: Option<&str>,
) {
    flag.store(true, Ordering::SeqCst);
    let res = super::mcp_tool_call(public, token, "ref_spaces", json!({})).await;
    flag.store(false, Ordering::SeqCst);
    assert!(!res.contains("HOST_EXTENSION_TIMEOUT_MARKER"), "{res}");
    super::assert_timeout_response(&res, notice);
}

async fn renamed_departure(public: SocketAddr, token: &str, prompt: &Value, id: &str) {
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}/join",
        prompt["space"]["id"].as_str().unwrap()
    );
    for first in [true, false] {
        let refused = json_call(
            public,
            ("POST", &path),
            token,
            json!({"name":"Alpha renamed", "code":prompt["join_code"], "rename_of":id}),
            422,
        )
        .await;
        assert_eq!(refused["code"], "validation.failed");
        assert_eq!(refused["exit_code"], 2);
        assert_eq!(refused["errors"][0]["field"], "code");
        assert_eq!(refused["errors"][0]["code"], "invalid");
        assert_eq!(
            refused["detail"]
                .as_str()
                .unwrap()
                .contains("disconnected Alpha"),
            first
        );
    }
    let joined = join(public, token, prompt, "Alpha", 200).await;
    assert!(joined.get("notice").is_none());
}

async fn refused_mcp_join_notice(public: SocketAddr, token: &str) {
    for first in [true, false] {
        let refused_mcp = mcp(
            public,
            token,
            "join_space",
            json!({"name":"Alpha", "code":"invalid-code"}),
        )
        .await;
        assert_eq!(refused_mcp["isError"], true, "{refused_mcp}");
        assert_eq!(
            refused_mcp["structuredContent"]["code"],
            "space.join_code_invalid"
        );
        assert_eq!(
            refused_mcp["structuredContent"]
                .get("notice")
                .and_then(Value::as_str)
                .is_some_and(|n| n.contains("disconnected Alpha")),
            first,
            "{refused_mcp}"
        );
        assert_eq!(
            refused_mcp["content"].as_array().unwrap().len(),
            if first { 2 } else { 1 },
            "{refused_mcp}"
        );
    }
}

async fn refused_join_notice(public: SocketAddr, token: &str, prompt: &Value) {
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}/join",
        prompt["space"]["id"].as_str().unwrap()
    );
    for first in [true, false] {
        let refused = json_call(
            public,
            ("POST", &path),
            token,
            json!({"name":"Alpha", "code":"invalid-code"}),
            409,
        )
        .await;
        assert_eq!(refused["code"], "space.join_code_invalid");
        assert_eq!(refused["exit_code"], 1);
        assert_eq!(
            refused["detail"]
                .as_str()
                .unwrap()
                .contains("disconnected Alpha"),
            first
        );
    }
}

async fn two_agents(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    prompt: &Value,
    tool: &str,
    (first, second): (&str, &str),
) -> (String, String, String) {
    let token = connection(addresses, alice, prompt, tool).await;
    let first_agent = join(addresses.0, &token, prompt, first, 200).await;
    let second_id = confirm_connection(addresses, &token, prompt, second, None).await;
    (
        token,
        first_agent["agent"]["id"].as_str().unwrap().to_owned(),
        second_id,
    )
}

async fn confirm_connection(
    addresses: (SocketAddr, SocketAddr),
    token: &str,
    prompt: &Value,
    name: &str,
    agent_id: Option<&str>,
) -> String {
    let mut body = json!({"name":name,"code":prompt["join_code"]});
    if agent_id.is_none() {
        body["new_agent"] = json!(true);
    }
    let pending = join_body(addresses.0, token, prompt, body, 202).await;
    let short = pending["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let browser = browser_session(addresses.1, "alice").await;
    let request = json_call(
        addresses.1,
        ("GET", &format!("/v1/namespaces/team/links/{short}")),
        &browser,
        Value::Null,
        200,
    )
    .await;
    let mut body =
        json!({"request":request["request"],"decision":"connect","name":name,"posts":false});
    if let Some(agent_id) = agent_id {
        body["agent"] = json!(agent_id);
    }
    let confirmed = json_call(
        addresses.1,
        ("POST", "/v1/namespaces/team/sign-ins"),
        &browser,
        body,
        200,
    )
    .await;
    confirmed["join"]["agent"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn confirm_room_prompt(addresses: (SocketAddr, SocketAddr), alice: &str) -> (String, Value) {
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"Confirm room"}),
        201,
    )
    .await;
    let prompt = json_call(
        addresses.1,
        (
            "GET",
            &format!(
                "/v1/namespaces/team/spaces/{}/join-prompt?tool=claude-app",
                space["slug"].as_str().unwrap()
            ),
        ),
        alice,
        Value::Null,
        200,
    )
    .await;
    (space["id"].as_str().unwrap().to_owned(), prompt)
}

async fn assert_narrow_own_status(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    _prompt: &Value,
    (beta_id, gamma_id): (&str, &str),
    recorder: &EventRecorder,
) -> String {
    let before = json_call(
        addresses.0,
        ("GET", &format!("/api/v1/namespaces/team/agents/{beta_id}")),
        alice,
        Value::Null,
        200,
    )
    .await;
    let x_id = before["sign_ins"][0]["id"].as_str().unwrap();
    let (confirm_space_id, confirm_prompt) = confirm_room_prompt(addresses, alice).await;
    let second = connection(addresses, alice, &confirm_prompt, "Many tool").await;
    join(addresses.0, &second, &confirm_prompt, "Beta", 409).await;
    let _ = recorder.take();
    confirm_connection(addresses, &second, &confirm_prompt, "Beta", Some(beta_id)).await;
    assert_http_confirmation_channels(recorder, beta_id, &confirm_space_id);
    let own = json_call(
        addresses.0,
        ("GET", &format!("/api/v1/namespaces/team/agents/{beta_id}")),
        &second,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(own["code"], "caller.person_only");
    let other = json_call(
        addresses.0,
        ("GET", &format!("/api/v1/namespaces/team/agents/{gamma_id}")),
        &second,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(other["code"], "caller.person_only");
    let own_start = mcp(addresses.0, &second, "get_session_start", json!({})).await;
    assert_eq!(own_start["structuredContent"]["agent"]["id"], beta_id);
    let serialized = own_start["structuredContent"].to_string();
    assert!(!serialized.contains(x_id), "{own_start}");
    assert!(!serialized.contains(gamma_id), "{own_start}");
    assert!(!serialized.contains("Gamma"), "{own_start}");
    let full = json_call(
        addresses.0,
        ("GET", &format!("/api/v1/namespaces/team/agents/{beta_id}")),
        alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(full["sign_ins"].as_array().unwrap().len(), 2, "{full}");
    assert!(full.to_string().contains(x_id), "{full}");
    assert!(full.to_string().contains(gamma_id), "{full}");
    second
}

fn assert_http_confirmation_channels(recorder: &EventRecorder, agent_id: &str, space_id: &str) {
    let agent: Uuid = agent_id.parse().unwrap();
    let space: Uuid = space_id.parse().unwrap();
    let events = recorder.take();
    let link = events
        .iter()
        .find(|event| {
            event.kind == "agent_sign_in.created"
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent)
        })
        .and_then(|event| event.actor.as_ref())
        .expect("agent_sign_in.created for HTTP confirmation");
    assert_eq!(link.channel, ActorChannel::Web, "{link:?}");
    let joined = events
        .iter()
        .find(|event| {
            event.kind == "member.joined"
                && event.refs.space_id == Some(space)
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent)
        })
        .and_then(|event| event.actor.as_ref())
        .expect("member.joined for HTTP confirmation");
    assert_eq!(joined.channel, ActorChannel::Web, "{joined:?}");
    assert_eq!(joined.sign_in_id, link.sign_in_id);
}

async fn assert_mcp_event_channels(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    prompt: &Value,
    recorder: &EventRecorder,
) {
    let tok = connection(addresses, alice, prompt, "MCP channel tool").await;
    let join_key = Uuid::now_v7().to_string();
    let _ = recorder.take();
    let joined = mcp(
        addresses.0,
        &tok,
        "join_space",
        json!({"name":"McpChannel","code":prompt["join_code"],"idempotency_key":join_key}),
    )
    .await;
    assert_eq!(joined["isError"], false, "{joined}");
    let replayed_join = mcp(
        addresses.0,
        &tok,
        "join_space",
        json!({"name":"McpChannel","code":prompt["join_code"],"idempotency_key":join_key}),
    )
    .await;
    assert_eq!(
        replayed_join["structuredContent"],
        joined["structuredContent"]
    );
    let agent_id: Uuid = joined["structuredContent"]["agent"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let join_events = recorder.take();
    assert_mcp_join_events(&join_events, agent_id);
    let create_key = Uuid::now_v7().to_string();
    let created = mcp(
        addresses.0,
        &tok,
        "create_space",
        json!({"name":"McpChannelBoard","idempotency_key":create_key}),
    )
    .await;
    assert_eq!(created["isError"], false, "{created}");
    let replayed_create = mcp(
        addresses.0,
        &tok,
        "create_space",
        json!({"name":"McpChannelBoard","idempotency_key":create_key}),
    )
    .await;
    assert_eq!(
        replayed_create["structuredContent"]["space"],
        created["structuredContent"]["space"]
    );
    let space_id: Uuid = created["structuredContent"]["space"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let create_events = recorder.take();
    assert_mcp_create_events(&create_events, agent_id, space_id);
}

fn assert_mcp_join_events(events: &[Event], agent_id: Uuid) {
    let links: Vec<_> = events
        .iter()
        .filter(|event| {
            event.kind == "agent_sign_in.created"
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent_id)
        })
        .collect();
    let joins: Vec<_> = events
        .iter()
        .filter(|event| {
            event.kind == "member.joined"
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent_id)
        })
        .collect();
    assert_eq!(links.len(), 1, "{events:?}");
    assert_eq!(joins.len(), 1, "{events:?}");
    assert_eq!(links[0].actor.as_ref().unwrap().channel, ActorChannel::Mcp);
    assert_eq!(joins[0].actor.as_ref().unwrap().channel, ActorChannel::Mcp);
}

fn assert_mcp_create_events(events: &[Event], agent_id: Uuid, space_id: Uuid) {
    let creates: Vec<_> = events
        .iter()
        .filter(|event| {
            event.kind == "space.created"
                && event.refs.space_id == Some(space_id)
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent_id)
        })
        .collect();
    let joins: Vec<_> = events
        .iter()
        .filter(|event| {
            event.kind == "member.joined"
                && event.refs.space_id == Some(space_id)
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(agent_id)
        })
        .collect();
    assert_eq!(creates.len(), 1, "{events:?}");
    assert_eq!(joins.len(), 1, "{events:?}");
    assert_eq!(
        creates[0].actor.as_ref().unwrap().channel,
        ActorChannel::Mcp
    );
    assert_eq!(joins[0].actor.as_ref().unwrap().channel, ActorChannel::Mcp);
}

async fn seed_bob_space_for_removal(
    addresses: (SocketAddr, SocketAddr),
    bob: &str,
) -> (Value, Value) {
    let bob_space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        bob,
        json!({"name":"Bob room"}),
        201,
    )
    .await;
    let slug = bob_space["slug"].as_str().unwrap();
    let bob_prompt = json_call(
        addresses.1,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=claude-app"),
        ),
        bob,
        Value::Null,
        200,
    )
    .await;
    (bob_space, bob_prompt)
}

async fn assert_sponsor_removal_on_rejoin(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    bob: &str,
    prompt: &Value,
) {
    let (bob_space, bob_prompt) = seed_bob_space_for_removal(addresses, bob).await;
    let slug = bob_space["slug"].as_str().unwrap();
    let tok = connection(addresses, alice, prompt, "Solo tool").await;
    let before = mcp(
        addresses.0,
        &tok,
        "join_space",
        json!({"name":"Solo","code":bob_prompt["join_code"]}),
    )
    .await;
    assert_eq!(before["isError"], true, "{before}");
    assert_eq!(
        before["structuredContent"]["code"],
        "space.sponsor_not_member"
    );
    json_call(
        addresses.0,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{slug}/members"),
        ),
        bob,
        json!({"person":"alice","role":"contributor"}),
        201,
    )
    .await;
    assert_eq!(
        join(addresses.0, &tok, &bob_prompt, "Solo", 200).await["join"],
        "joined"
    );
    let del = super::mounted_request(
        addresses.0,
        (
            "DELETE",
            &format!("/api/v1/namespaces/team/spaces/{slug}/members/alice"),
            Some(bob),
            "Content-Type: application/json\r\n",
            r#"{"confirm":true}"#,
        ),
    )
    .await;
    assert!(del.starts_with("HTTP/1.1 200 "), "{del}");
    assert!(del.contains(r#""outcome":"done""#), "{del}");
    assert_sponsor_removal_repeats(addresses.0, &tok, slug, &bob_prompt).await;
}

async fn assert_sponsor_removal_repeats(
    public: SocketAddr,
    tok: &str,
    slug: &str,
    bob_prompt: &Value,
) {
    for _ in 0..2 {
        let refused = mcp(
            public,
            tok,
            "join_space",
            json!({"name":"Solo","code":bob_prompt["join_code"]}),
        )
        .await;
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(
            refused["structuredContent"]["code"], "space.sponsor_removed",
            "{refused}"
        );
        let sc = &refused["structuredContent"];
        assert!(sc.get("notice").is_none(), "{refused}");
        let msg = sc["detail"].as_str().unwrap();
        let notice_text = sc.get("notice").and_then(Value::as_str).unwrap_or("");
        assert_eq!(
            msg.matches("alice was removed from Bob room.").count()
                + notice_text
                    .matches("alice was removed from Bob room.")
                    .count(),
            1,
            "{refused}"
        );
        let blocks = refused["content"].as_array().unwrap();
        assert_eq!(blocks.len(), 1, "{refused}");
        assert_eq!(
            blocks[0]["text"]
                .as_str()
                .unwrap()
                .matches("alice was removed from Bob room.")
                .count(),
            1,
            "{refused}"
        );
    }
    let http_path = format!("/api/v1/namespaces/team/spaces/{slug}/join");
    for _ in 0..2 {
        let refused = json_call(
            public,
            ("POST", &http_path),
            tok,
            json!({"name":"Solo","code":bob_prompt["join_code"]}),
            403,
        )
        .await;
        assert_eq!(refused["code"], "space.sponsor_removed", "{refused}");
        let detail = refused["detail"].as_str().unwrap();
        assert_eq!(
            detail.matches("alice was removed from Bob room.").count(),
            1,
            "{detail}"
        );
    }
}

async fn seed_bulk_spaces_for_agent(
    library: &LibraryState,
    owner: &Caller,
    agent_caller: &Caller,
    agent: &lorebay_core::AgentIdentity,
) {
    for idx in 0..105 {
        let space = lorebay_core::create_space_as_owner(
            library,
            owner,
            lorebay_core::NewSpace::new(format!("Bulk {idx}"), Some(format!("bulk-{idx}")))
                .unwrap(),
        )
        .await
        .unwrap();
        let prompt = lorebay_core::get_space_join_prompt(library, owner, &space.id)
            .await
            .unwrap();
        library
            .run_write(async |write| {
                write
                    .begin_agent_join(agent_caller, &space.id, &agent.name, true)
                    .await?;
                lorebay_core::admit_named_agent(
                    write,
                    agent_caller,
                    lorebay_core::AgentAdmissionInput {
                        graph_changed: false,
                        agent: agent.clone(),
                        code: prompt.join_code,
                        held: None,
                        now: lorebay_types::now_millis().unwrap(),
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
}

async fn owner_and_agent_callers(
    public: SocketAddr,
    alice: &str,
    token: &str,
) -> (Caller, Caller, lorebay_core::AgentIdentity) {
    let ns = json_call(
        public,
        ("GET", "/api/v1/namespaces/team"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let people = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/people"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let alice_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let owner = Caller::builder()
        .person_id(alice_id)
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_id(ns["id"].as_str().unwrap())
        .tenant_kind(lorebay_core::TenantKind::Org)
        .org_role(Some(lorebay_core::OrgRole::Admin))
        .build();
    let start = mcp(public, token, "get_session_start", json!({})).await;
    let agent = lorebay_core::AgentIdentity {
        id: start["structuredContent"]["agent"]["id"]
            .as_str()
            .unwrap()
            .to_owned(),
        name: start["structuredContent"]["agent"]["name"]
            .as_str()
            .unwrap()
            .to_owned(),
    };
    let agent_caller = Caller {
        agent: Some(agent.clone()),
        agent_sign_in_id: Some(
            start["structuredContent"]["binding"]["connection"]
                .as_str()
                .unwrap()
                .to_owned(),
        ),
        ..owner.clone()
    };
    (owner, agent_caller, agent)
}

async fn assert_create_past_page_one(
    public: SocketAddr,
    library: &LibraryState,
    alice: &str,
    token: &str,
) {
    let (owner, agent_caller, agent) = owner_and_agent_callers(public, alice, token).await;
    seed_bulk_spaces_for_agent(library, &owner, &agent_caller, &agent).await;
    let created = mcp(
        public,
        token,
        "create_space",
        json!({"name":"Page two space"}),
    )
    .await;
    assert_eq!(created["isError"], false, "{created}");
    let sc = &created["structuredContent"];
    assert!(
        sc["session_start"]["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == sc["space"]["id"]),
        "{sc}"
    );
    assert!(sc["session_start"].get("work").is_none(), "{sc}");
    assert_eq!(sc["session_start"]["tasks"], json!([]), "{sc}");
    assert_eq!(sc["session_start"]["more"], json!({"tasks": 0}), "{sc}");
}

async fn create_selected_space(public: SocketAddr, token: &str, selected: &str, default: &str) {
    let bound = mcp(
        public,
        token,
        "get_session_start",
        json!({"agent_id":default}),
    )
    .await;
    assert_eq!(bound["isError"], false, "{bound}");
    assert_eq!(bound["structuredContent"]["agent"]["id"], default);
    assert_bound_own_status(public, token, default).await;
    let custom = mcp(
        public,
        token,
        "get_session_start",
        json!({"agent_id":selected,"session_id":"custom-session"}),
    )
    .await;
    assert_eq!(custom["isError"], false, "{custom}");
    assert_eq!(
        custom["structuredContent"]["binding"]["session"],
        "custom-session"
    );
    let created = mcp(
        public,
        token,
        "create_space",
        json!({"session_id":"custom-session","name":"Beta board"}),
    )
    .await;
    assert_eq!(created["isError"], false);
    let result = &created["structuredContent"];
    assert_eq!(result["session_start"]["agent"]["id"], selected);
    assert_eq!(result["session_start"]["binding"]["agent"], selected);
    assert_eq!(
        result["session_start"]["binding"]["session"],
        "custom-session"
    );
    assert!(
        result["session_start"]["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|space| space["id"] == result["space"]["id"])
    );
    assert!(result["session_start"].get("work").is_none());
    assert_eq!(result["session_start"]["tasks"], json!([]));
    assert_eq!(result["session_start"]["more"], json!({"tasks": 0}));
    let unchanged = mcp(public, token, "get_session_start", json!({})).await;
    assert_eq!(unchanged["structuredContent"]["agent"]["id"], default);
}

async fn assert_bound_own_status(public: SocketAddr, token: &str, default: &str) {
    let refused = json_call(
        public,
        ("GET", &format!("/api/v1/namespaces/team/agents/{default}")),
        token,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(refused["code"], "caller.person_only");
}

async fn assert_agent_scoped_create_replay(
    public: SocketAddr,
    x_token: &str,
    y_token: &str,
    beta_id: &str,
    gamma_id: &str,
) {
    let key = Uuid::now_v7().to_string();
    let first = mcp(
        public,
        x_token,
        "create_space",
        json!({"agent_id":beta_id,"name":"Beta keyed","idempotency_key":key}),
    )
    .await;
    assert_eq!(first["isError"], false, "{first}");
    let first_id = first["structuredContent"]["space"]["id"].as_str().unwrap();
    let replayed_on_y = mcp(
        public,
        y_token,
        "create_space",
        json!({"name":"Beta keyed","idempotency_key":key}),
    )
    .await;
    assert_eq!(replayed_on_y["isError"], false, "{replayed_on_y}");
    assert_eq!(replayed_on_y["structuredContent"]["space"]["id"], first_id);
    let gamma_independent = mcp(
        public,
        x_token,
        "create_space",
        json!({"agent_id":gamma_id,"name":"Gamma keyed","idempotency_key":key}),
    )
    .await;
    assert_eq!(gamma_independent["isError"], false, "{gamma_independent}");
    let gamma_space_id = gamma_independent["structuredContent"]["space"]["id"]
        .as_str()
        .unwrap();
    assert!(
        Uuid::parse_str(gamma_space_id).is_ok(),
        "{gamma_independent}"
    );
    assert_ne!(gamma_space_id, first_id);
    assert_eq!(
        gamma_independent["structuredContent"]["session_start"]["agent"]["id"],
        gamma_id
    );
}

async fn paused_create_space(
    public: SocketAddr,
    policy: &Arc<TestCallerPolicy>,
    token: &str,
    args: Value,
    during_pause: impl AsyncFnOnce(),
) -> Value {
    policy.pause_create_space.store(true, Ordering::SeqCst);
    let paused = policy.create_space_paused.notified();
    tokio::pin!(paused);
    let tok = token.to_owned();
    let creating = tokio::spawn(async move { mcp(public, &tok, "create_space", args).await });
    timeout(Duration::from_secs(10), paused)
        .await
        .expect("create_space pause timed out");
    during_pause().await;
    policy.pause_create_space.store(false, Ordering::SeqCst);
    policy.resume_create_space.notify_one();
    timeout(Duration::from_secs(10), creating)
        .await
        .expect("create_space completion timed out")
        .unwrap()
}

async fn assert_select_and_create_races(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    prompt: &Value,
    policy: &Arc<TestCallerPolicy>,
) {
    let public = addresses.0;
    let team = "/api/v1/namespaces/team";
    let token = connection(addresses, alice, prompt, "Race tool").await;
    let joined = join(public, &token, prompt, "Racer", 200).await;
    let id = joined["agent"]["id"].as_str().unwrap();
    let space_id = prompt["space"]["id"].as_str().unwrap();
    let join_path = format!("{team}/spaces/{space_id}/join");
    let created = paused_create_space(
        public,
        policy,
        &token,
        json!({"name": "Rename race"}),
        async || {
            let res = json_call(
                public,
                ("POST", &join_path),
                &token,
                json!({"name":"Racer renamed","code":prompt["join_code"],"rename_of":id}),
                200,
            )
            .await;
            assert_eq!(res["agent"]["name"], "Racer renamed");
        },
    )
    .await;
    assert_eq!(created["isError"], false, "{created}");
    let sc = &created["structuredContent"];
    assert_eq!(sc["session_start"]["agent"]["name"], "Racer renamed");
    let slug = sc["space"]["slug"].as_str().unwrap();
    let members = json_call(
        public,
        ("GET", &format!("{team}/spaces/{slug}/members")),
        alice,
        Value::Null,
        200,
    )
    .await;
    let names: Vec<_> = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["agents"].as_array().unwrap())
        .filter_map(|a| a["agent"]["name"].as_str())
        .collect();
    assert_eq!(names, ["Racer renamed"]);
    assert_disconnect_creation_races(addresses, alice, (&token, id, prompt), policy).await;
}

async fn assert_disconnect_creation_races(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    (token, id, prompt): (&str, &str, &Value),
    policy: &Arc<TestCallerPolicy>,
) {
    let public = addresses.0;
    assert_paused_disconnect_refusal(
        (public, alice, token, id, policy),
        json!({"name": "Should not exist"}),
        "agent_sign_in.ended",
        |time| {
            format!(
                "alice disconnected Racer renamed from Team at {time}. \
                 To come back, alice reconnects Lorebay in this tool, then pastes a join prompt."
            )
        },
    )
    .await;
    assert_shared_disconnect_races(addresses, alice, prompt, policy).await;
    assert_absent_spaces(
        public,
        alice,
        &["Should not exist", "Shared should not exist"],
    )
    .await;
}

async fn disconnected_hhmm_utc(public: SocketAddr, alice: &str, agent_id: &str) -> String {
    let agent = json_call(
        public,
        ("GET", &format!("/api/v1/namespaces/team/agents/{agent_id}")),
        alice,
        Value::Null,
        200,
    )
    .await;
    let at = agent["disconnected"]["at"]
        .as_str()
        .expect("agent disconnection time");
    DateTime::parse_from_rfc3339(at)
        .expect("valid rfc3339 disconnection time")
        .with_timezone(&Utc)
        .format("%H:%M UTC")
        .to_string()
}

async fn assert_paused_disconnect_refusal(
    (public, alice, token, agent_id, policy): (
        SocketAddr,
        &str,
        &str,
        &str,
        &Arc<TestCallerPolicy>,
    ),
    args: Value,
    expected_code: &str,
    expected_message: impl FnOnce(&str) -> String,
) -> String {
    let disconnect_path = format!("/api/v1/namespaces/team/agents/{agent_id}/disconnect");
    let refused = paused_create_space(public, policy, token, args, async || {
        json_call(
            public,
            ("POST", &disconnect_path),
            alice,
            json!({"confirm":true}),
            200,
        )
        .await;
    })
    .await;
    let time = disconnected_hhmm_utc(public, alice, agent_id).await;
    let message = expected_message(&time);
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["structuredContent"]["code"], expected_code);
    assert_eq!(refused["structuredContent"]["detail"], message);
    message
}

async fn assert_shared_disconnect_races(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    prompt: &Value,
    policy: &Arc<TestCallerPolicy>,
) {
    let public = addresses.0;
    let (shared, shared_one, shared_two) = two_agents(
        addresses,
        alice,
        prompt,
        "Shared race",
        ("Shared one", "Shared two"),
    )
    .await;
    confirm_connection(addresses, &shared, prompt, "Shared three", None).await;
    let bound = mcp(
        public,
        &shared,
        "get_session_start",
        json!({"agent_id": shared_two}),
    )
    .await;
    assert_eq!(bound["isError"], false, "{bound}");
    let expected_shared_message = assert_paused_disconnect_refusal(
        (public, alice, &shared, &shared_one, policy),
        json!({"agent_id": shared_one, "name": "Shared should not exist"}),
        "agent.disconnected",
        |time| {
            format!(
                "alice disconnected Shared one from Team at {time}. \
                 To come back, alice pastes a join prompt into this chat."
            )
        },
    )
    .await;
    let bind_refused = mcp(
        public,
        &shared,
        "get_session_start",
        json!({"agent_id": shared_one}),
    )
    .await;
    assert_eq!(bind_refused["isError"], true, "{bind_refused}");
    assert_eq!(
        bind_refused["structuredContent"]["code"],
        "agent.disconnected"
    );
    assert_eq!(
        bind_refused["structuredContent"]["detail"],
        expected_shared_message
    );
    let kept_binding = mcp(public, &shared, "get_session_start", json!({})).await;
    assert_eq!(kept_binding["structuredContent"]["agent"]["id"], shared_two);
}

async fn assert_absent_spaces(public: SocketAddr, alice: &str, names: &[&str]) {
    let spaces = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/spaces?page_size=100"),
        alice,
        Value::Null,
        200,
    )
    .await;
    for absent in names {
        assert!(
            !spaces["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["name"] == *absent)
        );
    }
}

async fn org_departure(router: &axum::Router, token: &str, names: &str, empty: bool) {
    let refusal = expect_json(
        router,
        (Method::GET, "/api/v1/namespaces/team/session-start"),
        None,
        (Some(token), None),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(refusal["code"], "agent_sign_in.ended");
    let sentence = refusal["detail"].as_str().unwrap();
    assert!(sentence.contains("alice was removed from "));
    let ending = if empty { "." } else { "; host bring back" };
    assert!(
        sentence.contains(&format!(". {names} can't work there now{ending}")),
        "{sentence}"
    );
    assert_eq!(sentence.contains("host bring back alice to "), !empty);
    assert!(!sentence.contains("a Server admin"));
}

fn spaces_tool(library: Arc<OnceLock<LibraryState>>, fail_timeout: Arc<AtomicBool>) -> McpTool {
    McpTool::builder()
        .name("ref_spaces")
        .description("Read the caller's Core spaces.")
        .input_schema(
            json!({"type":"object","properties":{},"additionalProperties":false})
                .as_object()
                .cloned()
                .unwrap(),
        )
        .handler(Arc::new(move |caller: Caller, _: Value| {
            let library = library.clone();
            let fail_timeout = fail_timeout.clone();
            async move {
                if fail_timeout.load(Ordering::SeqCst) {
                    return Err(McpToolFailure::builder()
                        .code("server.timeout")
                        .detail("HOST_EXTENSION_TIMEOUT_MARKER")
                        .build()
                        .into());
                }
                let page = list_spaces(
                    library.get().unwrap(),
                    &caller,
                    PageOptions::builder()
                        .page_size(25_u64)
                        .cursor(None)
                        .build(),
                    None,
                )
                .await?;
                Ok(json!({"items":page.items,"next_cursor":page.next_cursor}))
            }
            .boxed()
        }))
        .build()
}

pub(super) async fn mcp(public: SocketAddr, token: &str, name: &str, arguments: Value) -> Value {
    let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments,"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"Host scenario","version":"1"},"io.modelcontextprotocol/clientCapabilities":{}}}});
    let headers = format!(
        "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2026-07-28\r\nMcp-Method: tools/call\r\nMcp-Name: {name}\r\n"
    );
    let response = mounted_body(
        &mounted_request(
            public,
            (
                "POST",
                "/mcp/team",
                Some(token),
                &headers,
                &body.to_string(),
            ),
        )
        .await,
        200,
    );
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

async fn request_waiting_override(public: SocketAddr, (person, agent): (&str, &str), empty: bool) {
    let base = "/api/v1/namespaces/team/spaces/words";
    json_call(
        public,
        ("POST", &format!("{base}/members")),
        person,
        json!({"person":"bob", "role":"contributor"}),
        201,
    )
    .await;
    let people = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/people"),
        person,
        Value::Null,
        200,
    )
    .await;
    let bob = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"]
        .clone();
    let asked = json_call(
        public,
        ("POST", &format!("{base}/requests/ask")),
        agent,
        json!({"to":bob,"question":"Which region?"}),
        201,
    )
    .await;
    if empty {
        assert!(asked["say"].is_null());
    } else {
        let say = asked["say"].as_str().unwrap();
        assert!(say.contains(&format!(
            "/team/words/requests/{}",
            asked["key"].as_str().unwrap()
        )));
        assert!(say.ends_with(asked["id"].as_str().unwrap()));
    }
}

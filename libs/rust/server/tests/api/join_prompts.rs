use std::net::SocketAddr;

use lorebay_core::{PersonWordPlace, ServerWords};
use lorebay_messages::{Value as MessageValue, message};
use serde_json::{Value, json};

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::languages::{HOST, messages};
use crate::listeners::{configure, request_headers, serve};

const ACCOUNT_PROMPT: &str = "/v1/namespaces/team/join-prompt";

#[tokio::test]
async fn space_token_excludes_org_admission_facts_from_agent_list_and_detail() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.sign_in.fresh_for = Some("15m".into());
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let words = ServerWords::default().entry_message(PersonWordPlace::AccountJoinPrompt, |_| None);
    let (serving, (public, internal, _)) =
        serve(users_file_builder(fixture.config.clone()).server_words(words)).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let joined = seed_org_agent_in_sales((public, internal), &alice).await;
    let token = json_call(
        internal,
        ("POST", "/v1/namespaces/team/tokens"),
        &alice,
        json!({"name":"ops-bot","space":"ops"}),
        201,
    )
    .await;
    assert_scoped_org_agent(
        internal,
        (&alice, token["secret"].as_str().unwrap()),
        joined["agent"]["id"].as_str().unwrap(),
    )
    .await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn seed_org_agent_in_sales(
    (public, internal): (SocketAddr, SocketAddr),
    alice: &str,
) -> Value {
    let spaces = "/v1/namespaces/team/spaces";
    for name in ["Ops", "Sales"] {
        json_call(internal, ("POST", spaces), alice, json!({"name":name}), 201).await;
    }
    let prompt = json_call(internal, ("GET", ACCOUNT_PROMPT), alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), alice, &prompt, "Codex").await;
    let joined = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/join"),
        &agent,
        json!({"name":"Harbor"}),
        201,
    )
    .await;
    let prompt = json_call(
        internal,
        ("GET", &format!("{spaces}/sales/join-prompt?tool=codex")),
        alice,
        Value::Null,
        200,
    )
    .await;
    join_space_agent(
        public,
        &agent,
        prompt["space"]["id"].as_str().unwrap(),
        ("Harbor", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    joined
}

async fn assert_scoped_org_agent(internal: SocketAddr, (alice, token): (&str, &str), id: &str) {
    let agents = "/v1/namespaces/team/agents";
    let detail = format!("{agents}/{id}");
    let unscoped = json_call(internal, ("GET", &detail), alice, Value::Null, 200).await;
    assert_eq!(unscoped["awaiting_first_space"], false);
    assert_eq!(unscoped["spaces"][0]["slug"], "sales");
    let list = json_call(internal, ("GET", agents), token, Value::Null, 200).await;
    let record = json_call(internal, ("GET", &detail), token, Value::Null, 200).await;
    for record in [&list["items"][0], &record] {
        assert_eq!(record["name"], "Harbor");
        assert_eq!(record["awaiting_first_space"], false, "{record}");
        assert_eq!(record["spaces"], json!([]));
        assert_ne!(record["connection"], "waiting_for_ok");
    }
}

#[tokio::test]
async fn get_account_join_prompt_uses_host_goal_in_connection_message() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let words = ServerWords::default().entry_message(PersonWordPlace::AccountJoinPrompt, |input| {
        Some(message!(
            messages,
            "ref-join-prompt",
            namespace = MessageValue::Text(input.namespace_id.clone())
        ))
    });
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .server_words(words);
    let (serving, (_, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    let path = format!("{ACCOUNT_PROMPT}?tool=codex");
    let answer = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let message = answer["connect_message"].as_str().unwrap();
    assert!(
        message.contains(answer["prompt"].as_str().unwrap()),
        "{message}"
    );
    assert!(!message.contains("create_space"), "{message}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_account_join_prompt_asks_for_first_space_with_namespace_id() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;

    for tool in ["codex", "antigravity"] {
        let path = format!("{ACCOUNT_PROMPT}?tool={tool}");
        let answer = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;

        let id = answer["namespace"]["id"].as_str().unwrap();
        for text in ["prompt", "connect_message"] {
            let text = answer[text].as_str().unwrap();
            assert!(text.contains("create_space"), "{text}");
            assert!(text.contains(&format!("namespace {id}")), "{text}");
        }
        assert_eq!(answer["in_space"], false);
        assert_eq!(answer["connected_tool"], Value::Null);
    }

    let discovery = json_call(internal, ("GET", "/v1/discovery"), &alice, Value::Null, 200).await;
    let other = json_call(
        internal,
        ("GET", &format!("{ACCOUNT_PROMPT}?tool=other")),
        &alice,
        Value::Null,
        200,
    )
    .await;
    let step = other["connect_step"].as_str().unwrap();
    let expected = format!(
        "{}/v1/skill",
        discovery["bases"]["api"]
            .as_str()
            .unwrap()
            .trim_end_matches('/')
    );
    assert!(step.contains(&expected), "{step}");
    assert!(
        !step.contains("github.com/lorebayai/lorebay/tree/"),
        "{step}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_account_join_prompt_asks_for_new_space_when_already_in_space() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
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
    let path = format!("{ACCOUNT_PROMPT}?tool=codex");
    let answer = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    assert_eq!(answer["in_space"], true);
    for field in ["prompt", "connect_message"] {
        let text = answer[field].as_str().unwrap();
        assert!(!text.contains("first"), "{text}");
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_account_join_prompt_refuses_agent() {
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
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), &alice, &prompt, "Planner").await;
    let code = prompt["join_code"].as_str().unwrap();
    let space = prompt["space"]["id"].as_str().unwrap();
    join_space_agent(public, &agent, space, ("Planner", code, 200)).await;

    let headers = format!("Authorization: Bearer {agent}\r\n");
    let response = request_headers(
        public,
        "GET",
        "/api/v1/namespaces/team/join-prompt",
        "",
        &headers,
    )
    .await;

    assert!(response.contains("caller.person_only"), "{response}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

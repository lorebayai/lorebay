use std::net::SocketAddr;

use serde_json::{Value, json};

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, mcp_tool_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, request_headers, serve};

const ACCOUNT_PROMPT: &str = "/v1/namespaces/team/join-prompt";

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

#[tokio::test]
async fn account_join_words_follow_the_registered_entry_and_surface() {
    use lorebay_core::{ServerWordPlace, ServerWords};
    use lorebay_types::Surface;

    for (words, expected, offered) in [
        (
            ServerWords::default().entry(ServerWordPlace::AccountJoinPrompt, |input| {
                Some(format!("Join at {} with join_org", input.mcp_address))
            }),
            Some("join_org"),
            true,
        ),
        (
            ServerWords::default().entry(ServerWordPlace::AccountJoinPrompt, |_| None),
            None,
            true,
        ),
        (
            ServerWords::default().entry_with_surface(
                ServerWordPlace::AccountJoinPrompt,
                Surface("not_released"),
                |_| Some("hidden words".into()),
            ),
            Some("create_space"),
            false,
        ),
    ] {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.users_file = Some(write_users_file(
            fixture.directory.path(),
            "users.json",
            &["alice"],
        ));
        let (serving, (_, internal, _)) =
            serve(users_file_builder(fixture.config.clone()).server_words(words)).await;
        let alice = browser_session(internal, "alice").await;
        let answer = json_call(
            internal,
            ("GET", &format!("{ACCOUNT_PROMPT}?tool=codex")),
            &alice,
            Value::Null,
            200,
        )
        .await;
        match expected {
            Some(text) => assert!(answer["prompt"].as_str().unwrap().contains(text)),
            None => assert!(answer["prompt"].is_null()),
        }
        assert!(
            answer["connect_message"]
                .as_str()
                .unwrap()
                .contains("create_space")
        );
        let discovery =
            json_call(internal, ("GET", "/v1/discovery"), &alice, Value::Null, 200).await;
        assert_eq!(discovery["capabilities"]["org_join_prompt"], offered);
        serving.abort();
        let _ = serving.await;
        fixture.close().await;
    }
}

#[tokio::test]
async fn org_join_admits_before_the_first_space_and_remembers_admission() {
    use lorebay_core::{ServerWordPlace, ServerWords};

    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let words = ServerWords::default().entry(ServerWordPlace::AccountJoinPrompt, |input| {
        Some(format!("Call join_org at {}", input.mcp_address))
    });
    let (serving, (public, internal, _)) =
        serve(users_file_builder(fixture.config.clone()).server_words(words)).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let prompt = json_call(internal, ("GET", ACCOUNT_PROMPT), &alice, Value::Null, 200).await;
    let token = oauth_agent_connection((public, internal), &alice, &prompt, "Claude Code").await;
    let joined = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/join"),
        &token,
        json!({"name":"Harbor"}),
        201,
    )
    .await;
    assert_eq!(joined["join"], "joined");
    assert!(joined["plugin_suggestion"].is_object());
    assert!(joined["space"].is_null());
    assert!(
        joined["next_step"]
            .as_str()
            .unwrap()
            .contains("create_space")
    );
    let agent = joined["agent"]["id"].as_str().unwrap();
    assert_org_admission_progress((public, internal), (&token, &alice), agent).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn first_org_admission_of_an_agent_already_in_a_space_returns_created() {
    use lorebay_core::{ServerWordPlace, ServerWords};

    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let words = ServerWords::default().entry(ServerWordPlace::AccountJoinPrompt, |_| None);
    let (serving, (public, internal, _)) =
        serve(users_file_builder(fixture.config.clone()).server_words(words)).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Launch"}),
        201,
    )
    .await;
    let prompt = json_call(
        internal,
        ("GET", &format!("{spaces}/launch/join-prompt?tool=codex")),
        &alice,
        Value::Null,
        200,
    )
    .await;
    let token = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    join_space_agent(
        public,
        &token,
        prompt["space"]["id"].as_str().unwrap(),
        ("Harbor", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    for status in [201, 200] {
        let answer = json_call(
            public,
            ("POST", "/api/v1/namespaces/team/join"),
            &token,
            json!({"name":"Harbor"}),
            status,
        )
        .await;
        assert_eq!(answer["join"], "joined");
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_org_admission_progress(
    (public, internal): (SocketAddr, SocketAddr),
    (token, alice): (&str, &str),
    agent: &str,
) {
    let record = json_call(
        internal,
        ("GET", &format!("/v1/namespaces/team/agents/{agent}")),
        alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(record["awaiting_first_space"], true);
    let again = mcp_tool_call(public, token, "join_org", json!({"name":"Harbor"})).await;
    assert!(again.contains("\"outcome\":\"done\""), "{again}");
    let refused = mcp_tool_call(
        public,
        token,
        "start_task",
        json!({"title":"Draft launch notes"}),
    )
    .await;
    assert!(refused.contains("agent.no_space"), "{refused}");
    let created = mcp_tool_call(public, token, "create_space", json!({"name":"Launch room"})).await;
    assert!(created.contains("Launch room"), "{created}");
    let record = json_call(
        internal,
        ("GET", &format!("/v1/namespaces/team/agents/{agent}")),
        alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(record["awaiting_first_space"], false);
    let current = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/join"),
        token,
        json!({"name":"Harbor"}),
        200,
    )
    .await;
    assert!(current["next_step"].is_null());
    assert_eq!(current["spaces"][0]["name"], "Launch room");
}

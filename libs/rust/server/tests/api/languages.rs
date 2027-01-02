use std::net::SocketAddr;

use axum::Router;
use axum::routing::get;
use lorebay_core::{PersonWordPlace, ServerWords};
use lorebay_http::ProblemResponse;
use lorebay_messages::{HostCatalogs, Value as MessageValue, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, Server, ServerError};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{
    Fixture, ListenerAddresses, browser_session, join_space_agent, json_call, mcp_team_path,
    mcp_tool_call, oauth_agent_connection, users_file_builder, write_users_file,
};
use crate::listeners::{configure, request_headers, serve};

pub(super) mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "reference",
            "ref-gone = This item is gone.\n    .title = Gone\n\
             review-required = Review in progress.\n\
             ref-join-prompt = Call join_org with namespace { $namespace }.\n\
             ref-hold = Agent waits for host verification.\n\
             ref-approve = Approve\n\
             ref-decline = Decline\n\
             ref-step-fresh-vendor = { $device } wants to approve { $target }\n\
             ref-step-fresh-vendor-action = Approve\n\
             ref-step-fresh-vendor-confirmed = { $device } can approve { $target } now\n",
        ),
        File::new(
            "qaa",
            "reference",
            "ref-gone = «This item is gone.»\n    .title = «Gone»\n\
             review-required = «Review in progress.»\n\
             ref-join-prompt = [qaa] Call join_org with namespace { $namespace }.\n\
             ref-hold = «Agent waits for host verification.»\n\
             ref-step-fresh-vendor = «{ $device } wants to approve { $target }»\n\
             ref-step-fresh-vendor-action = «Approve»\n\
             ref-step-fresh-vendor-confirmed = «{ $device } can approve { $target } now»\n",
        ),
    ];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
    pub static REPEATED: Catalog = Catalog::new(&[
        File::new("en", "first", "ref-twice = Once.\n"),
        File::new("en", "second", "ref-twice = Twice.\n"),
    ]);
}

pub(super) const HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::MESSAGES],
};
const REPEATING_HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::REPEATED],
};

#[tokio::test]
async fn host_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/docs")
        .router(Router::new().route("/gone", get(gone)))
        .build();
    let builder = Server::builder(fixture.config.clone())
        .catalogs(HOST)
        .routes(vec![route]);
    let (serving, (public, _, _)) = serve(builder).await;

    let response = request_headers(
        public.unwrap(),
        "GET",
        "/docs/gone",
        "",
        "Accept-Language: qaa\r\n",
    )
    .await;

    let body = body(&response);
    assert_eq!(body["title"], "«Gone»", "{response}");
    assert_eq!(body["detail"], "«This item is gone.»", "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn startup_refuses_bad_catalogs() {
    let fixture = Fixture::new().await;
    let codes = ["ref.shared_id", "ref.shared.id"].map(|code| ErrorCode {
        code,
        status: 409,
        title: "Conflict",
        exit_code: 5,
    });
    let cases = [
        (
            Server::builder(fixture.config.clone()).catalogs(REPEATING_HOST),
            "ref-twice",
        ),
        (
            Server::builder(fixture.config.clone()).problem_codes(codes.to_vec()),
            "ref-shared-id",
        ),
    ];

    for (builder, named) in cases {
        let error = builder.build().await.unwrap_err();

        assert!(error.downcast_ref::<ServerError>().is_some(), "{error}");
        assert!(error.to_string().contains(named), "{error}");
    }
    fixture.close().await;
}

async fn gone() -> ProblemResponse {
    let code = ErrorCode {
        code: "ref.gone",
        status: 410,
        title: "Gone",
        exit_code: 4,
    };
    Problem::builder()
        .code(code)
        .detail(message!(messages, "ref-gone"))
        .build()
        .into()
}

fn body(response: &str) -> Value {
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    serde_json::from_str(body).unwrap()
}

const SPACES: &str = "/v1/namespaces/team/spaces";

#[tokio::test]
async fn get_space_join_prompt_follows_accept_language() {
    let fixture = language_fixture(&["alice"]).await;
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    create_ops(internal, &alice).await;
    let path = format!("{SPACES}/ops/join-prompt?tool=claude-app");
    let prompt = join_prompt_in_fixture_language(internal, &alice, &path).await;
    assert_fixture_text(&prompt["connect_step"]);
    assert_fixture_text(&prompt["connect_note"]);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_account_join_prompt_localizes_host_goal_for_person() {
    let fixture = language_fixture(&["alice"]).await;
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
    let prompt = join_prompt_in_fixture_language(
        internal,
        &alice,
        "/v1/namespaces/team/join-prompt?tool=codex",
    )
    .await;
    assert_fixture_text(&prompt["prompt"]);
    assert_fixture_text(&prompt["connect_step"]);
    let pasted = prompt["connect_message"].as_str().unwrap();
    assert!(
        pasted.contains("Call join_org with namespace ") && !pasted.contains("[qaa]"),
        "{pasted}"
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn disconnect_agent_words_sponsor_refusal_in_request_language() {
    let fixture = language_fixture(&["alice", "bob"]).await;
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let bob = browser_session(internal, "bob").await;
    let response = mounted_request(
        internal,
        (
            "POST",
            "/v1/namespaces/team/agents/Harbor/disconnect",
            Some(&bob),
            "Content-Type: application/json\r\nAccept-Language: qaa\r\n",
            r#"{"sponsor":"alice"}"#,
        ),
    )
    .await;
    let refused = mounted_body(&response, 403);
    assert_eq!(refused["code"], "access.role_not_allowed", "{refused}");
    assert_fixture_text(&refused["detail"]);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_session_start_names_person_language() {
    let fixture = language_fixture(&["alice"]).await;
    let (serving, addresses) = serve(users_file_builder(fixture.config.clone())).await;
    let (public, agent, space) = agent_of_fixture_language(addresses).await;
    let start = mcp_result(
        public,
        &agent,
        "get_session_start",
        json!({"space_id": space}),
    )
    .await;
    assert_eq!(start["structuredContent"]["language"], "qaa", "{start}");
    let text = start["structuredContent"]["text"].as_str().unwrap();
    assert!(
        text.contains("for alice in qaa, unless the space or alice says otherwise."),
        "{text}"
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn get_personal_context_returns_disclosure_in_person_language() {
    let fixture = language_fixture(&["alice"]).await;
    let (serving, addresses) = serve(users_file_builder(fixture.config.clone())).await;
    let (public, agent, space) = agent_of_fixture_language(addresses).await;
    let result = mcp_result(
        public,
        &agent,
        "get_personal_context",
        json!({"space_id":space}),
    )
    .await;
    assert_fixture_text(&result["structuredContent"]["disclosure"]);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn mcp_tool_refusal_stays_english_when_person_prefers_qaa() {
    let fixture = language_fixture(&["alice"]).await;
    let (serving, addresses) = serve(users_file_builder(fixture.config.clone())).await;
    let (public, agent, _) = agent_of_fixture_language(addresses).await;
    let result = mcp_result(
        public,
        &agent,
        "get_personal_context",
        json!({"space_id":Uuid::now_v7()}),
    )
    .await;
    assert_eq!(result["isError"], true, "{result}");
    let detail = result["structuredContent"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("doesn't exist or you don't have access") && !detail.contains("[qaa]"),
        "{detail}"
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn read_request_card_serves_escaped_locale_tables() {
    let fixture = language_fixture(&["alice"]).await;
    let (serving, addresses) = serve(users_file_builder(fixture.config.clone())).await;
    let (public, agent, _) = agent_of_fixture_language(addresses).await;
    let result = mcp_read_resource(public, &agent, "ui://requests/request-card.html").await;
    let html = result["contents"][0]["text"].as_str().unwrap();
    let (_, after_open) = html
        .split_once("<script type=\"application/json\" id=\"messages\">")
        .unwrap();
    let (raw, _) = after_open.split_once("</script>").unwrap();
    for forbidden in ['<', '>', '&', '\u{2028}', '\u{2029}'] {
        assert!(!raw.contains(forbidden), "unescaped {forbidden:?} in {raw}");
    }
    let parsed: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(parsed["en"]["waitUnderMinute"], "<1 min");
    let qaa = parsed["qaa"].as_object().unwrap();
    assert!(!qaa.is_empty());
    for (key, value) in qaa {
        match value {
            Value::String(_) => assert_fixture_text(value),
            Value::Object(forms) => {
                for form in forms.values() {
                    assert_fixture_text(form);
                }
            }
            other => panic!("unexpected {key} value: {other}"),
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn language_fixture(people: &[&str]) -> Fixture {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        people,
    ));
    fixture
}

async fn create_ops(internal: SocketAddr, person: &str) {
    json_call(
        internal,
        ("POST", SPACES),
        person,
        json!({"name":"Ops"}),
        201,
    )
    .await;
}

async fn join_prompt_in_fixture_language(internal: SocketAddr, person: &str, path: &str) -> Value {
    let response = mounted_request(
        internal,
        ("GET", path, Some(person), "Accept-Language: qaa\r\n", ""),
    )
    .await;
    let (headers, _) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        headers.contains("\r\ncontent-language: qaa\r\n"),
        "{headers}"
    );
    assert!(headers.contains("\r\nvary: Accept-Language"), "{headers}");
    mounted_body(&response, 200)
}

async fn agent_of_fixture_language(
    (public, internal, _): ListenerAddresses,
) -> (SocketAddr, String, String) {
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    json_call(
        internal,
        ("PATCH", "/v1/me/appearance"),
        &alice,
        json!({"language":"qaa"}),
        200,
    )
    .await;
    create_ops(internal, &alice).await;
    let path = format!("{SPACES}/ops/join-prompt?tool=codex");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), &alice, &prompt, "Codex").await;
    let space = prompt["space"]["id"].as_str().unwrap().to_owned();
    join_space_agent(
        public,
        &agent,
        &space,
        ("Harbor", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    (public, agent, space)
}

async fn mcp_result(public: SocketAddr, agent: &str, tool: &str, args: Value) -> Value {
    let response = mcp_tool_call(public, agent, tool, args).await;
    mounted_body(&response, 200)["result"].clone()
}

async fn mcp_read_resource(public: SocketAddr, token: &str, uri: &str) -> Value {
    let path = mcp_team_path(token);
    let payload =
        json!({"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":uri}}).to_string();
    let response = mounted_request(
        public,
        (
            "POST",
            &path,
            Some(token),
            "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Protocol-Version: 2025-03-26\r\nMcp-Method: resources/read\r\n",
            &payload,
        ),
    )
    .await;
    mounted_body(&response, 200)["result"].clone()
}

fn assert_fixture_text(value: &Value) {
    assert!(
        value.as_str().is_some_and(|text| text.starts_with("[qaa]")),
        "{value}"
    );
}

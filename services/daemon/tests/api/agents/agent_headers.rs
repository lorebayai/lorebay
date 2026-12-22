use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::claim_renewals::{
    create_held, mint_ok, post_renewal, read_task, rfc3339_millis, setup_pair,
    setup_two_agents_in_sign_in,
};
use crate::helpers::{
    Server, assert_problem, authorize_for, call, list_page, namespace_path, namespace_space_path,
};

const AGENT: &str = "Lorebay-Agent";
const SESSION: &str = "Lorebay-Session";

/// Headers, then the refusal's status, code, field and field code.
type Refusal<'a> = (
    &'a [(&'a str, &'a str)],
    u16,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
);

async fn send(
    (server, tokens): (&Server, &Value),
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut request = server
        .client
        .request(method, format!("{}{path}", server.api_base()))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    request.send().await.unwrap()
}

async fn delivers(server: &Server, tokens: &Value, headers: &[(&str, &str)]) -> bool {
    let path = namespace_path("/people");
    let response = send((server, tokens), Method::GET, &path, headers, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    body.get("session_start").is_some() || body.get("space_context").is_some()
}

#[tokio::test]
async fn web_api_acts_as_named_agent_on_shared_sign_in() {
    let server = Server::start().await;
    let (person, space, (id_a, ta), (id_b, tb), _, _, tokens) =
        setup_two_agents_in_sign_in(&server).await;
    for (agent, task) in [(id_a, ta), (id_b, tb)] {
        let task_path = format!(
            "{}/tasks/{}",
            namespace_space_path(&space),
            task["task_id"].as_str().unwrap()
        );
        let response = send(
            (&server, &tokens),
            Method::POST,
            &format!("{task_path}/checkpoints"),
            &[(AGENT, &agent)],
            json!({"headline": "Named"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let added: Value = response.json().await.unwrap();
        assert_eq!(added["checkpoint"]["agent"]["id"], agent.as_str());
        let history = list_page(&server, &person, &format!("{task_path}/history"), &[]).await;
        let items = history["items"].as_array().unwrap();
        assert!(items.contains(&added["checkpoint"]), "{history}");
    }
    server.stop().await;
}

#[tokio::test]
async fn web_api_checkpoint_keeps_claim_with_named_session() {
    let server = Server::start().await;
    let (person, space, agent) = setup_pair(&server).await;
    let space = space["id"].as_str().unwrap();
    let callers = (&server, &person, &agent.tokens);
    let held = create_held(callers, space, "Held", "chat-1").await;
    let task = held["task_id"].as_str().unwrap();
    let response = send(
        (&server, &agent.tokens),
        Method::POST,
        &format!("{}/tasks/{task}/checkpoints", namespace_space_path(space)),
        &[(SESSION, "chat-1")],
        json!({"headline": "From the shell"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let before = read_task(&server, &person, space, task).await;
    let access = agent.tokens["access_token"].as_str().unwrap();
    let renewal = mint_ok(&server, access).await;
    let token = renewal["renewal_token"].as_str().unwrap();
    let body = json!({"task_id": task, "session_id": "chat-1"});
    sleep(Duration::from_millis(5)).await;
    let renewed = post_renewal(&server, "team", token, body).await;
    assert_eq!(renewed.status(), StatusCode::OK);
    let renewed: Value = renewed.json().await.unwrap();
    assert!(
        rfc3339_millis(&renewed["claim"]["lapses_at"])
            > rfc3339_millis(&before["claim"]["lapses_at"]),
        "{renewed}"
    );
    server.stop().await;
}

#[tokio::test]
async fn web_api_refuses_call_without_usable_agent() {
    let server = Server::start().await;
    let (person, _, (agent, _), _, _, _, tokens) = setup_two_agents_in_sign_in(&server).await;
    let path = namespace_path("/agents");
    let unknown = "01890000-0000-7000-8000-000000000000";
    let long = "s".repeat(257);
    let cases: [Refusal; 5] = [
        (&[], 422, "agent.not_named", None, None),
        (&[(AGENT, unknown)], 404, "not_found.generic", None, None),
        (
            &[(AGENT, "")],
            422,
            "validation.failed",
            Some(AGENT),
            Some("invalid"),
        ),
        (
            &[(AGENT, &agent), (SESSION, &long)],
            422,
            "validation.failed",
            Some(SESSION),
            Some("too_long"),
        ),
        (&[(AGENT, &agent)], 403, "caller.person_only", None, None),
    ];
    for (headers, status, code, field, field_code) in cases {
        let response = send((&server, &tokens), Method::GET, &path, headers, Value::Null).await;
        let status = StatusCode::from_u16(status).unwrap();
        let problem = assert_problem(response, status, code).await;
        assert_eq!(problem["errors"][0]["field"].as_str(), field, "{problem}");
        assert_eq!(
            problem["errors"][0]["code"].as_str(),
            field_code,
            "{problem}"
        );
    }
    let ignored = &[(AGENT, "")];
    let response = send((&server, &person), Method::GET, &path, ignored, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn list_people_follows_named_agent_and_session() {
    let server = Server::start().await;
    let (person, _, (harbor, _), (tern, _), _, _, tokens) =
        setup_two_agents_in_sign_in(&server).await;
    let first = [(AGENT, harbor.as_str()), (SESSION, "shell-1")];
    let second = [(AGENT, harbor.as_str()), (SESSION, "shell-2")];
    assert!(delivers(&server, &tokens, &first).await);
    assert!(!delivers(&server, &tokens, &first).await);
    assert!(delivers(&server, &tokens, &second).await);
    let other = authorize_for(&server, &person, "Other").await;
    let session = json!({"session_id": "chat-x"});
    call(&server, &other, "get_session_start", session).await;
    let path = namespace_path("/people");
    let chat = [(SESSION, "chat-x")];
    let response = send((&server, &tokens), Method::GET, &path, &chat, Value::Null).await;
    assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "agent.not_named",
    )
    .await;
    let bind = json!({"agent_id": tern, "session_id": "chat-x"});
    call(&server, &tokens, "get_session_start", bind).await;
    let response = send((&server, &tokens), Method::GET, &path, &chat, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    server.stop().await;
}

fn documented_agent_headers(operation: &Value) -> usize {
    [AGENT, SESSION]
        .iter()
        .filter(|name| {
            operation["parameters"].as_array().is_some_and(|all| {
                all.iter()
                    .any(|parameter| parameter["name"] == **name && parameter["in"] == "header")
            })
        })
        .count()
}

async fn refuses_repeated_agent(
    server: &Server,
    tokens: &Value,
    (method, path): (&str, &str),
    operation: &Value,
) -> bool {
    let url: Vec<_> = path
        .split('/')
        .map(|part| match part {
            "{namespace}" => "team",
            part if part.starts_with('{') => "x",
            part => part,
        })
        .collect();
    let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
    // A route refuses another media type before it reads its caller.
    let media = match operation["requestBody"]["content"].get("application/octet-stream") {
        Some(_) => "application/octet-stream",
        None => "application/json",
    };
    let response = server
        .internal(method, &url.join("/"), "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .header(AGENT, "a")
        .header(AGENT, "a")
        .header("content-type", media)
        .body("{}")
        .send()
        .await
        .unwrap();
    let body: Value = response.json().await.unwrap_or_default();
    body["code"] == "validation.failed" && body["errors"][0]["field"] == AGENT
}

#[tokio::test]
async fn openapi_names_agent_headers_on_exactly_routes_that_read_them() {
    let server = Server::configured(|config| {
        config["release"]["comments"] = json!(true);
        config["release"]["previews"] = json!(true);
    })
    .await;
    let (_, _, agent) = setup_pair(&server).await;
    let request = server.internal(Method::GET, "/openapi.json", "127.0.0.1");
    let document: Value = request.send().await.unwrap().json().await.unwrap();
    let people = &document["paths"]["/v1/namespaces/{namespace}/people"]["get"];
    assert_eq!(documented_agent_headers(people), 2, "{people}");
    for (path, item) in document["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let documented = documented_agent_headers(operation);
            if !path.starts_with("/v1/namespaces/{namespace}") {
                assert_eq!(documented, 0, "{method} {path}");
                continue;
            }
            let call = (method.as_str(), path.as_str());
            let refused = refuses_repeated_agent(&server, &agent.tokens, call, operation).await;
            assert_eq!(documented, if refused { 2 } else { 0 }, "{method} {path}");
        }
    }
    server.stop().await;
}

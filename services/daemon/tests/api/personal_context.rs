use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, create_space,
    exchange_client_with, list_page, namespace_space_path,
};

pub(crate) fn pc_path() -> String {
    format!("{}/personal-context", namespace_space_path("team"))
}

pub(crate) fn assert_private(response: Response) -> Response {
    assert_eq!(
        response.headers()["cache-control"],
        "private, no-store",
        "Personal context answers must never be cached"
    );
    assert!(
        response.headers().get("etag").is_none(),
        "Personal context answers carry no ETag"
    );
    response
}

#[expect(
    clippy::too_many_arguments,
    reason = "the request helper keeps the transport, credential, method, path, headers, and body together"
)]
async fn send_person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut request = server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    assert_private(request.send().await.unwrap())
}

#[expect(
    clippy::too_many_arguments,
    reason = "the request helper keeps the transport, credential, method, path, headers, and body together"
)]
async fn send_agent(
    server: &Server,
    tokens: &Value,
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
    assert_private(request.send().await.unwrap())
}

async fn person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    send_person(server, tokens, method, path, &[], body).await
}

async fn agent_call(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    send_agent(server, tokens, method, path, &[], body).await
}

async fn setup() -> (Server, Value, Value) {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Personal agent").await;
    (server, owner, agent)
}

async fn pending_agent(server: &Server, owner: &Value) -> Value {
    let patched = server
        .internal(Method::PATCH, &namespace_space_path("team"), "127.0.0.1")
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .json(&json!({"agent_ok": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(patched.status(), StatusCode::OK);
    let client = server.register_client("Pending agent").await;
    let tokens = exchange_client_with(server, &client, owner, REDIRECT_URI, Some(false)).await;
    let prompt = list_page(
        server,
        owner,
        &format!("{}/join-prompt?tool=other", namespace_space_path("team")),
        &[],
    )
    .await;
    let joined = server
        .json(
            Method::POST,
            &format!("{}/join", namespace_space_path("team")),
            json!({"name": "Pending agent", "code": prompt["join_code"]}),
            Some(tokens["access_token"].as_str().unwrap()),
        )
        .await;
    assert_eq!(joined.status(), StatusCode::ACCEPTED);
    tokens
}

#[tokio::test]
async fn read_personal_context_hides_proposal_until_approved() {
    let (server, owner, agent) = setup().await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    assert_eq!(initial.status(), StatusCode::OK);
    let initial: Value = initial.json().await.unwrap();
    let revision = initial["revision"].as_str().unwrap().to_owned();
    let saved = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": "line one"}),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved: Value = saved.json().await.unwrap();
    let revision = saved["revision"].as_str().unwrap().to_owned();
    let proposed = agent_call(
        &server,
        &agent,
        Method::POST,
        &format!("{pc}/proposals"),
        json!({"revision": revision, "text": "agent suggestion one"}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let proposal = proposed["proposal"]["id"].as_str().unwrap().to_owned();
    let second_agent = authorize_for(&server, &owner, "Second agent").await;
    let seen = agent_call(&server, &second_agent, Method::GET, &pc, Value::Null).await;
    assert_eq!(seen.status(), StatusCode::OK);
    let seen: Value = seen.json().await.unwrap();
    let text = seen["text"].as_str().unwrap();
    assert!(
        text.contains("line one"),
        "second agent sees saved lines: {seen}"
    );
    assert!(!seen.to_string().contains("agent suggestion one"));
    assert!(seen.get("proposals").is_none());
    let approved = person(
        &server,
        &owner,
        Method::POST,
        &format!("{pc}/proposals/{proposal}/approve"),
        json!({"revision": revision}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let read = agent_call(&server, &second_agent, Method::GET, &pc, Value::Null).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert!(
        read.json::<Value>().await.unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("agent suggestion one")
    );
    server.stop().await;
}

#[tokio::test]
async fn personal_context_refuses_callers_without_the_required_authority() {
    let (server, owner, agent) = setup().await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    let initial: Value = initial.json().await.unwrap();
    let revision = initial["revision"].as_str().unwrap();
    assert_problem(
        agent_call(
            &server,
            &agent,
            Method::DELETE,
            &pc,
            json!({"revision": revision, "confirm": true}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_problem(
        person(
            &server,
            &owner,
            Method::POST,
            &format!("{pc}/proposals"),
            json!({"revision": revision, "text": "person proposal"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "knowledge.agent_only",
    )
    .await;
    let client = server.register_client("Shared agent").await;
    let shared =
        authorize_for_client_with(&server, &client, &owner, REDIRECT_URI, Some(true)).await;
    assert_problem(
        send_agent(&server, &shared.tokens, Method::GET, &pc, &[], Value::Null).await,
        StatusCode::FORBIDDEN,
        "agent_sign_in.audience_not_allowed",
    )
    .await;
    let pending = pending_agent(&server, &owner).await;
    assert_problem(
        agent_call(&server, &pending, Method::GET, &pc, Value::Null).await,
        StatusCode::FORBIDDEN,
        "agent.join_waiting",
    )
    .await;
    server.stop().await;
}

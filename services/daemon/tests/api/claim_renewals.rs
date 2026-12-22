use std::time::Duration;

use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::device_sign_in::{codes, decide, exchange};
use crate::helpers::{
    AuthorizedAgent, DEVICE_A, NEWEST_VERSION, REDIRECT_URI, Server, Settings, TEST_PASSWORD,
    TEST_USERNAME, assert_problem, authorize_for, call, confirm_agent_join,
    create_password_session_ok, create_space, decode_claims, exchange_client_with, list_page,
    login, mcp_call, namespace_path, namespace_space_path, request, two_people,
};
use crate::tasks::helpers::expire_claim;

async fn mint_renewal(server: &Server, namespace: &str, bearer: &str) -> Response {
    server
        .json(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/sign-ins/current/renewal-token"),
            json!({}),
            Some(bearer),
        )
        .await
}

pub(crate) async fn post_renewal(
    server: &Server,
    namespace: &str,
    bearer: &str,
    body: Value,
) -> Response {
    server
        .json(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/sign-ins/current/claim-renewals"),
            body,
            Some(bearer),
        )
        .await
}

async fn post_raw_route(
    server: &Server,
    namespace: &str,
    route: &str,
    bearer: Option<&str>,
    body: &str,
) -> Response {
    let mut builder = server
        .client
        .post(format!(
            "http://{}/api/v1/namespaces/{namespace}/sign-ins/current/{route}",
            server.address
        ))
        .header("content-type", "application/json")
        .body(body.to_owned());
    if let Some(token) = bearer {
        builder = builder.bearer_auth(token);
    }
    builder.send().await.unwrap()
}

pub(crate) async fn read_task(
    server: &Server,
    person: &Value,
    space_id: &str,
    task_id: &str,
) -> Value {
    let path = format!("{}/tasks/{task_id}", namespace_space_path(space_id));
    let response = request(server, person, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

pub(crate) async fn mint_ok(server: &Server, access: &str) -> Value {
    let response = mint_renewal(server, "team", access).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    response.json().await.unwrap()
}

pub(crate) fn rfc3339_millis(value: &Value) -> i64 {
    DateTime::parse_from_rfc3339(value.as_str().unwrap())
        .unwrap()
        .timestamp_millis()
}

pub(crate) async fn create_held(
    callers: (&Server, &Value, &Value),
    space: &str,
    title: &str,
    sid: &str,
) -> Value {
    let (server, person, agent) = callers;
    let created = call(
        server,
        agent,
        "start_task",
        json!({"space_id": space, "title": title, "session_id": sid}),
    )
    .await;
    let task_id = created["task_id"].as_str().unwrap();
    let full = read_task(server, person, space, task_id).await;
    json!({"task_id": task_id, "claim": full["claim"]})
}

pub(crate) async fn setup_pair(server: &Server) -> (Value, Value, AuthorizedAgent) {
    let person = server.tokens().await;
    let space = create_space(server, &person, "Renewal Space").await;
    let agent = server.authorize_agent("Harbor").await;
    (person, space, agent)
}

async fn verify_rotated_generation(
    server: &Server,
    agent: &AuthorizedAgent,
    old_token: &str,
    task_id: &str,
    sign_in_id: &str,
) {
    let refreshed = server
        .refresh_oauth(
            &agent.client_id,
            agent.tokens["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    let fresh_access = refreshed.json::<Value>().await.unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let rotated = mint_ok(server, &fresh_access).await;
    assert_eq!(rotated["generation"], 2);
    assert_eq!(rotated["sign_in_id"], sign_in_id);
    assert_problem(
        post_renewal(
            server,
            "team",
            old_token,
            json!({"task_id": task_id, "session_id": "sess-1"}),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    let ok = post_renewal(
        server,
        "team",
        rotated["renewal_token"].as_str().unwrap(),
        json!({"task_id": task_id, "session_id": "sess-1"}),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
}

async fn verify_post_expiry_renewal(
    server: &Server,
    space_id: &str,
    token: &str,
    t1: &Value,
    t2: &Value,
) {
    let body = json!({"task_id": t1["task_id"], "session_id": "sess-1"});
    let resp = post_renewal(server, "team", token, body).await;
    let status = resp.status();
    let text = resp.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    let renewed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(renewed["task_id"], t1["task_id"]);
    assert_eq!(renewed["state"], "working");
    assert_eq!(renewed["claim"]["lapsed"], false);
    assert!(
        rfc3339_millis(&renewed["claim"]["lapses_at"]) > rfc3339_millis(&t1["claim"]["lapses_at"])
    );
    for absent in ["outcome", "title", "body", "arrivals"] {
        assert!(renewed.get(absent).is_none(), "{renewed}");
    }
    let fresh_person = server.tokens().await;
    let t2_after = read_task(
        server,
        &fresh_person,
        space_id,
        t2["task_id"].as_str().unwrap(),
    )
    .await;
    assert_eq!(
        rfc3339_millis(&t2_after["claim"]["lapses_at"]),
        rfc3339_millis(&t2["claim"]["lapses_at"])
    );
}

fn assert_claim_stopped(after: &Value, before: &Value) {
    assert!(
        after["claim"].is_null()
            || rfc3339_millis(&after["claim"]["lapses_at"])
                == rfc3339_millis(&before["claim"]["lapses_at"]),
        "{after}"
    );
}

#[tokio::test]
async fn renewal_token_extends_held_claim_after_access_token_expires() {
    let server =
        Server::start_with_settings(Settings::builder().access_seconds(1_u64).build()).await;
    let (person, space, agent) = setup_pair(&server).await;
    let space_id = space["id"].as_str().unwrap();
    let t1 = create_held(
        (&server, &person, &agent.tokens),
        space_id,
        "Task 1",
        "sess-1",
    )
    .await;
    let t2 = create_held(
        (&server, &person, &agent.tokens),
        space_id,
        "Task 2",
        "sess-2",
    )
    .await;
    let access = agent.tokens["access_token"].as_str().unwrap();
    let expected_sid = decode_claims(access)["sid"].as_str().unwrap().to_owned();
    let minted = mint_ok(&server, access).await;
    let token1 = minted["renewal_token"].as_str().unwrap();
    assert!(token1.starts_with("lbr_"));
    assert_eq!(minted["sign_in_id"], expected_sid);
    assert_eq!(minted["generation"], 1);
    sleep(Duration::from_secs(62)).await;
    let expired = request(
        &server,
        &agent.tokens,
        Method::GET,
        &format!("{}/tasks", namespace_space_path(space_id)),
        Value::Null,
    )
    .await;
    assert_problem(expired, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
    verify_post_expiry_renewal(&server, space_id, token1, &t1, &t2).await;
    verify_rotated_generation(
        &server,
        &agent,
        token1,
        t1["task_id"].as_str().unwrap(),
        &expected_sid,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn renewal_token_scope_containment_and_tenant_boundary() {
    let server = Server::start().await;
    let (person, space, agent) = setup_pair(&server).await;
    let space_id = space["id"].as_str().unwrap();
    let t1 = create_held(
        (&server, &person, &agent.tokens),
        space_id,
        "Scoped",
        "sess-1",
    )
    .await;
    let minted = mint_ok(&server, agent.tokens["access_token"].as_str().unwrap()).await;
    let renewal = minted["renewal_token"].as_str().unwrap();
    let mcp = mcp_call(&server, "tools/list", NEWEST_VERSION, renewal).await;
    assert_eq!(mcp.status(), StatusCode::UNAUTHORIZED);
    assert!(mcp.headers().contains_key("www-authenticate"));
    let web_api = server
        .json(
            Method::GET,
            &format!("{}/tasks", namespace_space_path(space_id)),
            Value::Null,
            Some(renewal),
        )
        .await;
    assert_problem(web_api, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
    assert_problem(
        mint_renewal(&server, "team", renewal).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    for body in [
        json!({}),
        json!({"task_id": t1["task_id"], "session_id": "sess-1"}),
    ] {
        assert_problem(
            post_renewal(&server, "foreign-namespace", renewal, body).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_problem(
        post_raw_route(
            &server,
            "foreign-namespace",
            "claim-renewals",
            Some(renewal),
            "{bad",
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

async fn cli_bearer(server: &Server) -> String {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let dc = codes(server).await;
    let decision = decide(server, &dc, &browser, "confirm", Some("team")).await;
    assert_eq!(decision.status(), StatusCode::OK);
    let resp = exchange(server, "lorebay-cli", &dc).await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json::<Value>().await.unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn check_claim_renewal_validation(
    server: &Server,
    access: &str,
    renewal: &str,
    task_id: &str,
) {
    assert_problem(
        post_raw_route(server, "team", "renewal-token", Some(access), "{bad").await,
        StatusCode::BAD_REQUEST,
        "validation.malformed",
    )
    .await;
    assert_problem(
        server
            .json(
                Method::POST,
                "/v1/namespaces/team/sign-ins/current/renewal-token",
                json!({"extra": 1}),
                Some(access),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_problem(
        post_raw_route(server, "team", "claim-renewals", None, "{bad").await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert_problem(
        post_raw_route(server, "team", "claim-renewals", Some(renewal), "{bad").await,
        StatusCode::BAD_REQUEST,
        "validation.malformed",
    )
    .await;
    for body in [
        json!({}),
        json!({"task_id": task_id, "session_id": "   "}),
        json!({"task_id": "T-1", "session_id": "sess-1"}),
        json!({"task_id": task_id, "session_id": "sess-1", "extra": 1}),
    ] {
        assert_problem(
            post_renewal(server, "team", renewal, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

async fn verify_passthrough_cases(
    server: &Server,
    agent: &Value,
    renewal: &str,
    task_id: &str,
    initial_lapses_at: &Value,
) {
    let body = json!({"task_id": task_id, "session_id": "other-session"});
    let other = post_renewal(server, "team", renewal, body).await;
    let status = other.status();
    let text = other.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    let unchanged: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(unchanged["state"], "working");
    assert_eq!(
        rfc3339_millis(&unchanged["claim"]["lapses_at"]),
        rfc3339_millis(initial_lapses_at)
    );
    let done = json!({
        "task_id": task_id,
        "state": "done",
        "result": {"headline": "Finished"},
        "session_id": "sess-1",
    });
    call(server, agent, "finish_task", done).await;
    let body = json!({"task_id": task_id, "session_id": "sess-1"});
    assert_problem(
        post_renewal(server, "team", renewal, body).await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
}

#[tokio::test]
async fn renewal_token_mint_caller_validation_and_passthrough() {
    let server = Server::start().await;
    let (person, space, agent) = setup_pair(&server).await;
    let space_id = space["id"].as_str().unwrap();
    let t1 = create_held(
        (&server, &person, &agent.tokens),
        space_id,
        "Held",
        "sess-1",
    )
    .await;
    let task_id = t1["task_id"].as_str().unwrap();
    let access = agent.tokens["access_token"].as_str().unwrap();
    assert_problem(
        mint_renewal(&server, "team", person["access_token"].as_str().unwrap()).await,
        StatusCode::FORBIDDEN,
        "task.agent_only",
    )
    .await;
    let cli = cli_bearer(&server).await;
    assert_problem(
        mint_renewal(&server, "team", &cli).await,
        StatusCode::FORBIDDEN,
        "task.agent_only",
    )
    .await;
    assert_problem(
        post_raw_route(&server, "team", "claim-renewals", Some(access), "{bad").await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    let renewal = mint_ok(&server, access).await["renewal_token"]
        .as_str()
        .unwrap()
        .to_owned();
    check_claim_renewal_validation(&server, access, &renewal, task_id).await;
    verify_passthrough_cases(
        &server,
        &agent.tokens,
        &renewal,
        task_id,
        &t1["claim"]["lapses_at"],
    )
    .await;
    server.stop().await;
}

async fn find_agent_id(server: &Server, person: &Value, name: &str) -> String {
    list_page(server, person, &namespace_path("/agents"), &[]).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn start_task_for_agent(
    callers: (&Server, &Value, &Value),
    space_id: &str,
    agent_id: &str,
    sid: &str,
) -> Value {
    let (server, person, tokens) = callers;
    let created = call(
        server,
        tokens,
        "start_task",
        json!({"space_id": space_id, "title": sid, "agent_id": agent_id, "session_id": sid}),
    )
    .await;
    let task_id = created["task_id"].as_str().unwrap();
    let full = read_task(server, person, space_id, task_id).await;
    json!({"task_id": task_id, "claim": full["claim"]})
}

async fn join_second_agent(
    server: &Server,
    person: &Value,
    agent: &AuthorizedAgent,
    space_id: &str,
    name: &str,
) {
    let prompt_path = format!("{}/join-prompt?tool=other", namespace_space_path(space_id));
    let prompt = list_page(server, person, &prompt_path, &[]).await;
    let path = format!("{}/join", namespace_space_path(space_id));
    for (tokens, new_agent) in [
        (agent.tokens.clone(), true),
        (
            exchange_client_with(server, &agent.client_id, person, REDIRECT_URI, Some(false)).await,
            false,
        ),
    ] {
        let mut body = json!({"name": name, "code": prompt["join_code"]});
        if new_agent {
            body["new_agent"] = json!(true);
        }
        let joined = server
            .json(
                Method::POST,
                &path,
                body.clone(),
                tokens["access_token"].as_str(),
            )
            .await;
        let joined = if joined.status() == StatusCode::CONFLICT {
            server
                .json(Method::POST, &path, body, tokens["access_token"].as_str())
                .await
        } else {
            joined
        };
        if joined.status() == StatusCode::ACCEPTED {
            let waiting: Value = joined.json().await.unwrap();
            confirm_agent_join(server, person, &waiting).await;
        } else {
            assert_eq!(joined.status(), StatusCode::OK);
        }
    }
}

pub(crate) async fn setup_two_agents_in_sign_in(
    server: &Server,
) -> (
    Value,
    String,
    (String, Value),
    (String, Value),
    String,
    String,
    Value,
) {
    let (person, space, agent) = setup_pair(server).await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    join_second_agent(server, &person, &agent, &space_id, "Tern").await;
    let id_a = find_agent_id(server, &person, "Harbor").await;
    let id_b = find_agent_id(server, &person, "Tern").await;
    let ta =
        start_task_for_agent((server, &person, &agent.tokens), &space_id, &id_a, "sess-a").await;
    let tb =
        start_task_for_agent((server, &person, &agent.tokens), &space_id, &id_b, "sess-b").await;
    let access = agent.tokens["access_token"].as_str().unwrap();
    let sign_in_id = decode_claims(access)["sid"].as_str().unwrap().to_owned();
    let renewal = mint_ok(server, access).await["renewal_token"]
        .as_str()
        .unwrap()
        .to_owned();
    (
        person,
        space_id,
        (id_a, ta),
        (id_b, tb),
        sign_in_id,
        renewal,
        agent.tokens,
    )
}

async fn confirm_post(server: &Server, person: &Value, path: &str) {
    let resp = request(server, person, Method::POST, path, json!({"confirm": true})).await;
    let status = resp.status();
    let text = resp.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{path}: {text}");
}

#[tokio::test]
async fn renewal_token_refused_on_sign_in_and_agent_disconnect() {
    let server = Server::start().await;
    let (person, space_id, (id_a, ta), (id_b, tb), sign_in_id, renewal, _) =
        setup_two_agents_in_sign_in(&server).await;
    confirm_post(
        &server,
        &person,
        &namespace_path(&format!("/agents/{id_a}/disconnect")),
    )
    .await;
    let body_a = json!({"task_id": ta["task_id"], "session_id": "sess-a", "agent_id": id_a});
    assert_problem(
        post_renewal(&server, "team", &renewal, body_a).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    let ta_after = read_task(&server, &person, &space_id, ta["task_id"].as_str().unwrap()).await;
    assert_claim_stopped(&ta_after, &ta);
    let body_b = json!({"task_id": tb["task_id"], "session_id": "sess-b", "agent_id": id_b});
    assert_eq!(
        post_renewal(&server, "team", &renewal, body_b.clone())
            .await
            .status(),
        StatusCode::OK
    );
    confirm_post(
        &server,
        &person,
        &namespace_path(&format!("/sign-ins/{sign_in_id}/disconnect")),
    )
    .await;
    assert_problem(
        post_renewal(&server, "team", &renewal, body_b).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    server.stop().await;
}

async fn setup_space_agent_with_renewal(
    server: &Server,
    person: &Value,
    space_name: &str,
    agent_name: &str,
    session_id: &str,
) -> (String, String, Value, String) {
    let space = create_space(server, person, space_name).await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let agent = authorize_for(server, person, agent_name).await;
    let agent_id = find_agent_id(server, person, agent_name).await;
    let task = create_held((server, person, &agent), &space_id, agent_name, session_id).await;
    let renewal = mint_ok(server, agent["access_token"].as_str().unwrap()).await["renewal_token"]
        .as_str()
        .unwrap()
        .to_owned();
    (space_id, agent_id, task, renewal)
}

async fn confirm_delete(server: &Server, person: &Value, path: &str) {
    let resp = request(
        server,
        person,
        Method::DELETE,
        path,
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn renewal_token_refused_on_space_removal_and_sponsor_departure() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    create_space(&server, &alice, "Keep Space").await;
    let (a_space, a_agent_id, t_alice, r_alice) =
        setup_space_agent_with_renewal(&server, &alice, "Alice Space", "AliceAgent", "s-a").await;
    let (_, _, t_bob, r_bob) =
        setup_space_agent_with_renewal(&server, &bob, "Bob Space", "BobAgent", "s-b").await;
    let rm_agent_path = format!("{}/agents/{a_agent_id}", namespace_space_path(&a_space));
    confirm_delete(&server, &alice, &rm_agent_path).await;
    let a_body = json!({"task_id": t_alice["task_id"], "session_id": "s-a"});
    assert_problem(
        post_renewal(&server, "team", &r_alice, a_body).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    let a_after = read_task(
        &server,
        &alice,
        &a_space,
        t_alice["task_id"].as_str().unwrap(),
    )
    .await;
    assert_claim_stopped(&a_after, &t_alice);
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[(TEST_USERNAME, TEST_PASSWORD)]).await;
    let b_body = json!({"task_id": t_bob["task_id"], "session_id": "s-b"});
    assert_problem(
        post_renewal(&server, "team", &r_bob, b_body).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn renewal_token_refuses_overdue_planned_claim_with_claim_lapsed() {
    let server = Server::start().await;
    let (person, space, agent) = setup_pair(&server).await;
    let space_id = space["id"].as_str().unwrap();
    let parent = create_held(
        (&server, &person, &agent.tokens),
        space_id,
        "Parent",
        "sess-parent",
    )
    .await;
    let planned = call(
        &server,
        &agent.tokens,
        "create_task",
        json!({"space_id": space_id, "title": "Planned child", "parent": parent["task_id"]}),
    )
    .await;
    call(
        &server,
        &agent.tokens,
        "claim_task",
        json!({"task_id": planned["task_id"], "session_id": "sess-1"}),
    )
    .await;
    let renewal =
        mint_ok(&server, agent.tokens["access_token"].as_str().unwrap()).await["renewal_token"]
            .as_str()
            .unwrap()
            .to_owned();
    expire_claim(&server, &planned, Duration::from_secs(86_460)).await;
    let body = json!({"task_id": planned["task_id"], "session_id": "sess-1"});
    assert_problem(
        post_renewal(&server, "team", &renewal, body).await,
        StatusCode::CONFLICT,
        "task.claim_lapsed",
    )
    .await;
    server.stop().await;
}

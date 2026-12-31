use lorebay_http::REQUEST_ID_HEADER;
use reqwest::header::HeaderMap;
use reqwest::{Method, Response, StatusCode, header};
use serde_json::{Value, json};

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, authorize_for, create_password_session_for, create_space, list, login,
    namespace_path, namespace_space_path, request, two_people,
};

use crate::space_members::helpers::pending_member_join;

use super::helpers::*;

#[tokio::test]
async fn get_link_hides_open_space_offer_from_agent_cli_and_removed_person() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let req = submit_in(&server, &alice, "team", creation("Open request")).await;
    let tok = token(&req["short_link"]);
    let bob_login = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob_login, "Bob agent").await;
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let query = "?expect=r&offer_join=true";
    assert_eq!(
        link_answer_query(&server, &bob_agent, tok, query).await,
        link_answer_query(&server, &bob_agent, "zzzzzzzz", query).await
    );
    assert_eq!(
        link_answer_query(&server, &bob_login, tok, query).await,
        link_answer_query(&server, &bob_login, "zzzzzzzz", query).await
    );
    let join = format!("{}/join", namespace_space_path("team"));
    let joined = request(&server, &bob_login, Method::POST, &join, json!({})).await;
    assert_eq!(joined.status(), StatusCode::OK);
    let remove = format!("{}/members/bob", namespace_space_path("team"));
    let removed = request(
        &server,
        &alice,
        Method::DELETE,
        &remove,
        json!({"confirm": true}),
    )
    .await;
    let status = removed.status();
    let text = removed.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        browser_link_answer(&server, &bob_browser, tok, query).await,
        browser_link_answer(&server, &bob_browser, "zzzzzzzz", query).await
    );
    server.stop().await;
}

async fn setup_agent_join_lead(server: &Server, alice: &Value) -> (String, String) {
    create_space(server, alice, "Team").await;
    let gate = request(
        server,
        alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(gate.status(), StatusCode::OK);
    let add_bob = format!("{}/members", namespace_space_path("team"));
    let added = request(
        server,
        alice,
        Method::POST,
        &add_bob,
        json!({"person":"bob","role":"admin"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    pending_member_join(server, alice, "Newcomer").await;
    let rows = list(server, alice, &requests_path()).await;
    let join = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent_join"].is_object())
        .unwrap();
    (
        join["id"].as_str().unwrap().to_owned(),
        token(&join["short_link"]).to_owned(),
    )
}

#[tokio::test]
async fn get_link_hides_approved_agent_join_from_removed_lead() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let (req_id, tok) = setup_agent_join_lead(&server, &alice).await;
    let bob_login = login(&server, "bob").await;
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let approve = format!("{}/requests/{req_id}/approve", namespace_space_path("team"));
    let approved = browser_request(&server, &bob_browser, Method::POST, &approve)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(approved.status(), StatusCode::OK);
    let remove = format!("{}/members/bob", namespace_space_path("team"));
    let removed = request(
        &server,
        &alice,
        Method::DELETE,
        &remove,
        json!({"confirm":true}),
    )
    .await;
    let status = removed.status();
    let text = removed.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    let renamed = request(
        &server,
        &alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"name":"Renamed","slug":"renamed"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_answers_as_unknown(&server, &bob_login, &tok).await;
    let query = "?expect=r&offer_join=true";
    assert_eq!(
        browser_link_answer(&server, &bob_browser, &tok, query).await,
        browser_link_answer(&server, &bob_browser, "zzzzzzzz", query).await
    );
    server.stop().await;
}

fn token(short_link: &Value) -> &str {
    short_link.as_str().unwrap().rsplit_once('/').unwrap().1
}

fn link_path(token: &str) -> String {
    namespace_path(&format!("/links/{token}"))
}

async fn link_answer(
    server: &Server,
    caller: &Value,
    token: &str,
) -> (StatusCode, HeaderMap, String) {
    link_answer_query(server, caller, token, "").await
}

async fn link_answer_query(
    server: &Server,
    caller: &Value,
    token: &str,
    query: &str,
) -> (StatusCode, HeaderMap, String) {
    let path = format!("{}{query}", link_path(token));
    answer(request(server, caller, Method::GET, &path, Value::Null).await).await
}

async fn browser_link_answer(
    server: &Server,
    session: &Value,
    token: &str,
    query: &str,
) -> (StatusCode, HeaderMap, String) {
    let path = format!("{}{query}", link_path(token));
    answer(
        browser_request(server, session, Method::GET, &path)
            .send()
            .await
            .unwrap(),
    )
    .await
}

/// The status, the headers except `date` and `x-request-id`, and the body of a response.
async fn answer(response: Response) -> (StatusCode, HeaderMap, String) {
    let status = response.status();
    let mut headers = response.headers().clone();
    headers.remove(header::DATE);
    headers.remove(REQUEST_ID_HEADER);
    (status, headers, response.text().await.unwrap())
}

async fn assert_answers_as_unknown(server: &Server, caller: &Value, token: &str) {
    let unknown = link_answer(server, caller, "zzzzzzzz").await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(link_answer(server, caller, token).await, unknown);
}

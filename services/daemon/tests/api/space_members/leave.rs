use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, authorize_for, create_space, join_agent_in_space, list_page, login,
    namespace_space_path, request,
};
use crate::idempotency::{replay, send};

use super::helpers::{add, setup_private, setup_with_space};

#[tokio::test]
async fn private_space_leave_with_reused_key_returns_not_found() {
    let (server, owner) = setup_private().await;
    let other = create_space(&server, &owner, "Open").await;
    let other_id = other["id"].as_str().unwrap();
    let bob = login(&server, "bob").await;
    let add_path = format!("{}/members", namespace_space_path(other_id));
    let added = request(
        &server,
        &owner,
        Method::POST,
        &add_path,
        json!({"person":"bob","role":"contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let (_, reused_key) = replay(
        &server,
        &bob,
        (
            Method::POST,
            &format!("{}/leave", namespace_space_path(other_id)),
        ),
        (json!({"confirm":true}), None),
        StatusCode::OK,
    )
    .await;
    let probe = send(
        &server,
        &bob,
        (
            Method::POST,
            &format!("{}/leave", namespace_space_path("team")),
            &reused_key,
        ),
        json!({"confirm":false}),
    )
    .await;
    assert_problem(probe, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn leave_route_previews_confirms_replays_and_hides_missing_space() {
    let (server, owner, space) = setup_with_space().await;
    let space_id = space["id"].as_str().unwrap();
    add(&server, &owner, "bob", "contributor").await;
    let bob = login(&server, "bob").await;

    let path = format!("{}/leave", namespace_space_path(space_id));
    let preview = assert_problem(
        request(&server, &bob, Method::POST, &path, json!({"confirm":false})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(preview["preview"][0], "You lose access to Team now.");

    let (done, _) = replay(
        &server,
        &bob,
        (Method::POST, &path),
        (json!({"confirm":true}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(done, json!({"outcome":"done"}));

    let missing = request(
        &server,
        &bob,
        Method::GET,
        &format!("{}/members", namespace_space_path("team")),
        Value::Null,
    )
    .await;
    assert_problem(missing, StatusCode::NOT_FOUND, "not_found.generic").await;

    let last = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/leave", namespace_space_path("team")),
        json!({"confirm":true}),
    )
    .await;
    assert_problem(last, StatusCode::CONFLICT, "space.last_owner").await;

    let foreign = request(
        &server,
        &bob,
        Method::POST,
        "/v1/namespaces/other-org/spaces/team/leave",
        json!({"confirm":true}),
    )
    .await;
    assert_problem(foreign, StatusCode::NOT_FOUND, "not_found.generic").await;

    let _ = list_page(&server, &owner, &namespace_space_path("team"), &[]).await;
    server.stop().await;
}

#[tokio::test]
async fn proposal_handoff_preview_follows_goal_recipient_instead_of_other_requests() {
    for explicit_goal in [false, true] {
        proposal_handoff(explicit_goal).await;
    }
}

async fn proposal_handoff(explicit_goal: bool) {
    let (server, owner, goal) = departure_proposal().await;
    let base = namespace_space_path("team");
    let goals = if explicit_goal {
        json!({"G-1":"carol"})
    } else {
        json!({})
    };
    let recipient = departure_recipient(&server, &owner, &goals).await;
    let other = if recipient == "bob" { "carol" } else { "bob" };
    let mut body = json!({"goals":goals,"requests":other,"confirm":false});
    let preview = assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{base}/leave"),
            body.clone(),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let items = preview["preview"].as_array().unwrap();
    let passed: Vec<_> = items
        .iter()
        .filter(|item| item["kind"] == "requests")
        .collect();
    assert_eq!(passed.len(), 1, "{preview}");
    assert_eq!(passed[0]["recipient"]["username"], recipient, "{preview}");
    body["confirm"] = json!(true);
    assert_eq!(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{base}/leave"),
            body
        )
        .await
        .status(),
        StatusCode::OK
    );
    let reader = login(&server, &recipient).await;
    let request = list_page(
        &server,
        &reader,
        &format!(
            "{base}/requests/{}",
            goal["proposed"]["request"]["key"].as_str().unwrap()
        ),
        &[],
    )
    .await;
    assert_eq!(request["waits_on"]["name"], recipient, "{request}");
    let read = list_page(&server, &reader, &format!("{base}/goals/G-1"), &[]).await;
    assert_eq!(read["owner"]["name"], recipient);
    server.stop().await;
}

async fn departure_proposal() -> (Server, Value, Value) {
    let (server, owner, space) = setup_with_space().await;
    add(&server, &owner, "bob", "owner").await;
    add(&server, &owner, "carol", "owner").await;
    let agent = authorize_for(&server, &owner, "Harbor").await;
    join_agent_in_space(
        &server,
        &owner,
        &agent,
        space["id"].as_str().unwrap(),
        "Harbor",
    )
    .await;
    let base = namespace_space_path("team");
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{base}/goals/propose"),
        json!({
            "title":"Launch plan", "outcome":{"parts":[{"quoted":"Ship the release"}]},
            "checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],"due":"2099-12-31",
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    (server, owner, goal)
}

async fn departure_recipient(server: &Server, owner: &Value, goals: &Value) -> String {
    let preview = assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &format!("{}/leave", namespace_space_path("team")),
            json!({"goals":goals,"confirm":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    preview["preview"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "goal")
        .unwrap()["recipient"]["username"]
        .as_str()
        .unwrap()
        .to_owned()
}

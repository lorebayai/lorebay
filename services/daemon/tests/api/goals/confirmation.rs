use super::*;
use crate::helpers::{DEVICE_A, create_password_session_for, create_password_session_ok};

use crate::requests::person_requests::web_post_with;

#[tokio::test]
async fn agents_cannot_decide_without_achievement_requests() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let other = authorize_for(&server, &person, "Scout").await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    for agent in [&agent, &other] {
        for tool in ["confirm_goal", "not_yet_goal"] {
            let mut input = json!({"goal_id":goal["id"]});
            if tool == "not_yet_goal" {
                input["reason"] = json!("Later");
            }
            let refusal = call_error(&server, agent, tool, input).await;
            assert_eq!(refusal["code"], "caller.person_only", "{refusal}");
        }
        for (action, input) in [
            ("confirm", json!({})),
            ("not-yet", json!({"reason":"Later"})),
        ] {
            for path in [
                format!("{GOALS}/G-1/{action}"),
                format!("{GOALS}/G-999/{action}"),
                format!("/v1/namespaces/team/spaces/missing/goals/G-1/{action}"),
            ] {
                let key = Uuid::now_v7().to_string();
                let response =
                    send(&server, agent, (Method::POST, &path, &key), input.clone()).await;
                assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
            }
        }
    }
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "active");
    assert_eq!(read["confirmation"], goal["confirmation"]);
    server.stop().await;
}

#[tokio::test]
async fn goal_step_up_refuses_another_owner_or_independent_pass() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["achievement_requests"] = json!(false)
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let body = json!({"goal":"G-1","space":"team","decision":"confirm","password":"wrong"});
    let response = web_post_with(
        &server,
        &bob,
        "/v1/namespaces/team/step-ups",
        ("127.0.0.1", None, None),
        body.clone(),
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let response = web_post_with(
        &server,
        &bob,
        "/v1/namespaces/bob/step-ups",
        ("127.0.0.1", None, None),
        body.clone(),
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let response = web_post_with(
        &server,
        &web,
        "/v1/namespaces/team/step-ups",
        ("127.0.0.1", None, None),
        body,
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

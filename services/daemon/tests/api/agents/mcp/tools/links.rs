use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, authorize_for, call, call_error, create_password_session_for, create_space,
    two_people_with_personal_spaces,
};
use crate::requests::person_requests::helpers::{body, creation, submit_in};
use crate::spaces::create_with_visibility;
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn call_get_link_opens_links_and_hides_unreadable_or_foreign_ones() {
    let server = two_people_with_personal_spaces().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Research agent").await;
    let space = call(&server, &agent, "get_space", json!({})).await;
    let space_link = space["short_link"].as_str().unwrap();
    let web = space_link.split_once("/s/").unwrap().0;
    let namespace = space["namespace"]["slug"].as_str().unwrap();
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"question":"Which road?", "wait":false}),
    )
    .await;
    let task = tasks::create(&server, &agent, SPACE, "Open link task").await;
    let task_key = task["key"].as_str().unwrap();
    let task_url = format!("{web}/{namespace}/{SPACE}/tasks/{task_key}");

    let opened_request = call(
        &server,
        &agent,
        "get_link",
        json!({"link": asked["short_link"]}),
    )
    .await;
    assert_eq!(opened_request["kind"], "request");
    assert_eq!(opened_request["id"], asked["id"]);
    assert_eq!(opened_request["key"], asked["key"]);
    assert_eq!(opened_request["short_link"], asked["short_link"]);
    assert_eq!(
        opened_request["address"],
        format!(
            "{web}/{namespace}/{SPACE}/requests/{}",
            asked["key"].as_str().unwrap()
        )
    );

    let opened_space = call(&server, &agent, "get_link", json!({"link": space_link})).await;
    assert_eq!(opened_space["kind"], "space");
    assert_eq!(opened_space["id"], space["id"]);
    assert_eq!(opened_space["short_link"], space_link);
    assert_eq!(
        opened_space["address"],
        format!("{web}/{namespace}/{SPACE}")
    );

    let opened_task = call(&server, &agent, "get_link", json!({"link": task_url})).await;
    assert_eq!(opened_task["kind"], "task");
    assert_eq!(opened_task["task_id"], task["task_id"]);
    assert_eq!(opened_task["key"], task["key"]);
    assert_eq!(opened_task["address"], task_url);

    let private = create_with_visibility(&server, &alice, "Private", "private").await;
    let hidden = submit_in(&server, &alice, "private", creation("Hidden")).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_space = body(
        browser_request(&server, &bob, Method::POST, "/v1/namespaces/bob/spaces")
            .json(&json!({"name": "Own"}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let unknown = call_error(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{web}/r/zzzzzzzz")}),
    )
    .await;
    assert_eq!(unknown["code"], "not_found.generic");
    for link in [
        private["short_link"].as_str().unwrap().to_owned(),
        hidden["short_link"].as_str().unwrap().to_owned(),
        bob_space["short_link"].as_str().unwrap().to_owned(),
        format!("{web}/bob/own"),
    ] {
        let error = call_error(&server, &agent, "get_link", json!({"link": link})).await;
        assert_eq!(error, unknown, "{link}");
    }
    server.stop().await;
}

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, authorize_for, call, call_error, create_password_session_for, create_space,
    namespace_space_path, request, two_people_with_personal_spaces,
};
use crate::knowledge::helpers::create as create_knowledge;
use crate::requests::person_requests::helpers::{body, creation, submit_in};
use crate::spaces::create_with_visibility;
use crate::tasks::helpers::{self as tasks, SPACE};

async fn team_setup() -> (Server, Value, Value, Value, String, String) {
    let server = two_people_with_personal_spaces().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Research agent").await;
    let space = call(&server, &agent, "get_space", json!({})).await;
    let web = space["short_link"]
        .as_str()
        .unwrap()
        .split_once("/s/")
        .unwrap()
        .0
        .to_owned();
    let namespace = space["namespace"]["slug"].as_str().unwrap().to_owned();
    (server, alice, agent, space, web, namespace)
}

#[tokio::test]
async fn call_get_link_opens_request_space_goal_task_and_knowledge_links() {
    let (server, alice, agent, space, web, ns) = team_setup().await;
    let space_link = space["short_link"].as_str().unwrap();
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"question":"Which?", "wait":false}),
    )
    .await;
    let req_key = asked["key"].as_str().unwrap();
    let goal: Value = request(&server, &alice, Method::POST, &format!("{}/goals", namespace_space_path(SPACE)), json!({"title":"Launch", "outcome":"Usable", "checks":[{"wording":"Works"}], "due":"2099-12-31"})).await.json().await.unwrap();
    let task = tasks::create(&server, &agent, SPACE, "Open link task").await;
    let task_url = format!("{web}/{ns}/{SPACE}/tasks/{}", task["key"].as_str().unwrap());
    let entry = create_knowledge(&server, &alice, "Q3 #1", "Summary", "Body").await;
    let open = |link: &str| call(&server, &agent, "get_link", json!({"link": link}));
    let req = open(asked["short_link"].as_str().unwrap()).await;
    assert_eq!(
        (&req["kind"], &req["id"]),
        (&json!("request"), &asked["id"])
    );
    let sp = open(space_link).await;
    assert_eq!((&sp["kind"], &sp["id"]), (&json!("space"), &space["id"]));
    let gl = open(goal["short_link"].as_str().unwrap()).await;
    assert_eq!((&gl["kind"], &gl["id"]), (&json!("goal"), &goal["id"]));
    let tk = open(&task_url).await;
    assert_eq!(
        (&tk["kind"], &tk["task_id"]),
        (&json!("task"), &task["task_id"])
    );
    let tr = open(&format!("{task_url}?request={req_key}")).await;
    assert_eq!(
        (&tr["kind"], &tr["target"]["task_id"]),
        (&json!("request"), &task["task_id"])
    );
    let sr = open(&format!("{space_link}?request={req_key}")).await;
    assert_eq!(
        (&sr["kind"], &sr["target"]["id"]),
        (&json!("request"), &space["id"])
    );
    let entry_url = format!("{web}/{ns}/{SPACE}/knowledge/Q3%20%231");
    let rev = open(&format!("{entry_url}/history?r=1")).await;
    assert_eq!(
        (&rev["kind"], &rev["id"], &rev["version"], &rev["address"]),
        (
            &json!("knowledge"),
            &entry["id"],
            &json!(1),
            &json!(entry_url)
        )
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_hides_unreadable_foreign_and_mismatched_links() {
    let (server, alice, agent, space, web, _ns) = team_setup().await;
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"question":"Which road?", "wait":false}),
    )
    .await;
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
    let req_token = asked["short_link"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1;
    let space_token = space["short_link"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1;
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
        format!("{web}/t/{req_token}"),
        format!("{web}/c/{space_token}"),
    ] {
        let error = call_error(&server, &agent, "get_link", json!({"link": link})).await;
        assert_eq!(error, unknown, "{link}");
    }
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_opens_history_named_entry() {
    let (server, alice, agent, _space, web, ns) = team_setup().await;
    let child = create_knowledge(&server, &alice, "Guide/history", "Summary", "Child").await;
    let child_url = format!("{web}/{ns}/{SPACE}/knowledge/Guide/history");
    let opened = call(&server, &agent, "get_link", json!({"link": child_url})).await;
    assert_eq!(
        (&opened["kind"], &opened["id"]),
        (&json!("knowledge"), &child["id"])
    );
    let reopened = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{child_url}?r=1")}),
    )
    .await;
    assert_eq!(reopened["id"], child["id"]);
    let goal: Value = request(
        &server,
        &alice,
        Method::POST,
        &format!("{}/goals", namespace_space_path(SPACE)),
        json!({"title":"G", "outcome":"O", "checks":[{"wording":"C"}], "due":"2099-12-31"}),
    )
    .await
    .json()
    .await
    .unwrap();
    let refused = call_error(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{}?compare=1..2", goal["short_link"].as_str().unwrap())}),
    )
    .await;
    assert_eq!(refused["code"], "not_found.generic");
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_opens_and_reopens_slash_file() {
    let (server, _alice, agent, _space, web, ns) = team_setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Slash file task").await;
    let uploaded = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id": task["task_id"], "name": "docs/report.txt", "description": "Report", "content": "hi", "encoding": "utf-8"}),
    )
    .await;
    let file_url = format!(
        "{web}/{ns}/{SPACE}/files/{}/docs/report.txt",
        task["key"].as_str().unwrap()
    );
    let file = call(&server, &agent, "get_link", json!({"link": file_url})).await;
    assert_eq!(
        (&file["kind"], &file["id"], &file["address"]),
        (&json!("file"), &uploaded["id"], &json!(file_url))
    );
    let again = call(
        &server,
        &agent,
        "get_link",
        json!({"link": file["address"]}),
    )
    .await;
    assert_eq!(again["id"], uploaded["id"]);
    server.stop().await;
}

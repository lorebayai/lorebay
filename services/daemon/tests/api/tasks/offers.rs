use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use typed_builder::TypedBuilder;

use crate::helpers::{
    Server, TEST_PASSWORD, authorize_for, call, create_space, join_agent_in_space, login,
    namespace_space_path, request,
};

use super::helpers::{SPACE, create, tasks_path};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OfferFixture {
    dana_agent: Value,
    sam_agent: Value,
    sam_id: String,
    task_id: String,
}

async fn setup_offer_fixture(server: &Server) -> OfferFixture {
    let dana = server.tokens().await;
    create_space(server, &dana, "Team").await;
    let members = format!("{}/members", namespace_space_path(SPACE));
    let added = request(
        server,
        &dana,
        Method::POST,
        &members,
        json!({"person": "sam", "role": "contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let sam = login(server, "sam").await;
    let dana_agent = authorize_for(server, &dana, "Dana agent").await;
    let sam_agent = authorize_for(server, &sam, "Sam agent").await;
    join_agent_in_space(server, &dana, &dana_agent, SPACE, "Dana agent").await;
    join_agent_in_space(server, &dana, &sam_agent, SPACE, "Sam agent").await;
    let spaces = call(server, &sam_agent, "list_spaces", json!({})).await;
    let sam_id = spaces["items"][0]["caller_person_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = create(server, &dana_agent, SPACE, "Press release").await;
    let task_id = task["task_id"].as_str().unwrap().to_owned();
    OfferFixture::builder()
        .dana_agent(dana_agent)
        .sam_agent(sam_agent)
        .sam_id(sam_id)
        .task_id(task_id)
        .build()
}

#[tokio::test]
async fn offer_over_http_accept_and_claim_over_mcp() {
    let users = [("alice", TEST_PASSWORD), ("sam", TEST_PASSWORD)];
    let server = Server::restart_with_users(TempDir::new().unwrap(), &users).await;
    let fx = setup_offer_fixture(&server).await;
    let offer_path = format!("{}/{}/offer", tasks_path(), fx.task_id);
    let offered = request(
        &server,
        &fx.dana_agent,
        Method::POST,
        &offer_path,
        json!({"to": fx.sam_id, "note": "Can you take this?"}),
    )
    .await;
    assert_eq!(offered.status(), StatusCode::CREATED);
    let offered: Value = offered.json().await.unwrap();
    let request_id = offered["id"].as_str().unwrap().to_owned();
    let take_id = offered["words"]["take_option_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let before = call(
        &server,
        &fx.sam_agent,
        "get_task",
        json!({"task_id": fx.task_id}),
    )
    .await;
    assert_eq!(before["state"], "planned");
    assert_eq!(before["offer"]["request_id"], request_id);
    assert_eq!(before["offer"]["to"]["id"], fx.sam_id);
    assert_eq!(before["offer"]["taken"], false);

    call(
        &server,
        &fx.sam_agent,
        "answer_request",
        json!({"request_id": request_id, "option": take_id, "quote": "Take it"}),
    )
    .await;
    let taken = call(
        &server,
        &fx.sam_agent,
        "get_task",
        json!({"task_id": fx.task_id}),
    )
    .await;
    assert_eq!(taken["state"], "planned");
    assert_eq!(taken["offer"]["taken"], true);

    let claimed = call(
        &server,
        &fx.sam_agent,
        "claim_task",
        json!({"task_id": fx.task_id}),
    )
    .await;
    assert_eq!(claimed["state"], "working");
    assert_eq!(claimed["offer"], Value::Null);
    server.stop().await;
}

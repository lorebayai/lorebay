use chrono::{TimeDelta, Utc};
use lorebay_core::decode_task_id;
use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DeriveIden};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{SPACE, create, setup, space_member, tasks_path};
use crate::helpers::{
    Server, TEST_PASSWORD, assert_problem, call, list_page, login, namespace_space_path, request,
};

const WORDS: &str = "Could you check whether the draft is still running?";

#[derive(DeriveIden)]
enum SpaceTask {
    LastHolderWriteAt,
    Quiet,
    RandomId,
    Table,
}

async fn mark_quiet(server: &Server, task: &Value) {
    let id = decode_task_id(task["task_id"].as_str().unwrap()).unwrap();
    let database = server.open_database().await;
    let updated = database
        .execute(
            &Query::update()
                .table(SpaceTask::Table)
                .value(SpaceTask::Quiet, true)
                .value(
                    SpaceTask::LastHolderWriteAt,
                    (Utc::now() - TimeDelta::hours(5)).fixed_offset(),
                )
                .and_where(Expr::col(SpaceTask::RandomId).eq(id))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    database.close().await.unwrap();
}

async fn ask(server: &Server, caller: &Value, task: &Value, field: &str) -> Response {
    let task = task[field].as_str().unwrap();
    let path = format!("{}/{task}/ask-sponsor", tasks_path());
    request(server, caller, Method::POST, &path, json!({"words": WORDS})).await
}

#[tokio::test]
async fn ask_sponsor_sends_question_to_quiet_tasks_sponsor() {
    let (server, sponsor, agent) = setup().await;
    space_member(&server, &sponsor, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Prepare the draft").await;
    mark_quiet(&server, &task).await;
    let path = format!(
        "{}/{}/ask-sponsor",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    for words in [" ".to_owned(), "x".repeat(100_001)] {
        let response = request(&server, &bob, Method::POST, &path, json!({"words": words})).await;
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "words");
    }
    let detail_path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
    let detail = list_page(&server, &bob, &detail_path, &[]).await;
    let expected = json!({"person_id": detail["person_id"], "agent_id": detail["agent_id"]});
    for field in ["person_id", "agent_id"] {
        let mut stale = expected.clone();
        stale[field] = json!(Uuid::nil());
        let response = request(
            &server,
            &bob,
            Method::POST,
            &path,
            json!({"words": WORDS, "expected": stale}),
        )
        .await;
        assert_problem(response, StatusCode::CONFLICT, "task.state_invalid").await;
    }
    let response = request(
        &server,
        &bob,
        Method::POST,
        &path,
        json!({"words": WORDS, "expected": expected}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let queued: Value = response.json().await.unwrap();
    assert_eq!(queued["outcome"], "done");
    let id = queued["id"].as_str().unwrap();
    let path = format!("{}/requests/{id}", namespace_space_path(SPACE));
    let question = list_page(&server, &sponsor, &path, &[]).await;
    assert_eq!(question["kind"], "question");
    assert_eq!(question["status"], "pending");
    assert_eq!(question["waits_on"]["name"], "alice");
    assert_eq!(question["asker"]["name"], "bob");
    assert_eq!(question["task"]["task_id"], task["task_id"]);
    assert_eq!(question["words"]["question"], WORDS);
    assert_eq!(question["blocking"], false);
    server.stop().await;
}

#[tokio::test]
async fn ask_sponsor_sends_question_from_working_task() {
    let (server, sponsor, agent) = setup().await;
    space_member(&server, &sponsor, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Prepare the draft").await;
    let response = ask(&server, &bob, &task, "key").await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let question: Value = response.json().await.unwrap();
    assert_eq!(question["words"]["question"], WORDS);
    assert_eq!(question["waits_on"]["name"], "alice");
    let path = format!(
        "{}/{}/finish",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let response = request(&server, &agent, Method::POST, &path,
        json!({"state":"failed", "reason":"Route unavailable", "tried":"Checked access", "needs":"Review", "next":"Choose another route"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        ask(&server, &bob, &task, "key").await.status(),
        StatusCode::CREATED
    );
    server.stop().await;
}

#[tokio::test]
async fn ask_goal_sponsor_opens_goal_question() {
    let (server, sponsor, agent) = setup().await;
    space_member(&server, &sponsor, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let path = format!("{}/goals", namespace_space_path(SPACE));
    let response = request(&server, &sponsor, Method::POST, &path,
        json!({"title":"Release", "outcome":"Release ready", "checks":[{"wording":"Route ready"}], "due":"2099-12-31"})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let path = format!("{path}/G-1");
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{path}/pursue"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let goal = list_page(&server, &sponsor, &path, &[]).await;
    let response = request(
        &server,
        &bob,
        Method::POST,
        &format!("{path}/ask-sponsor"),
        json!({"agent":goal["pursuer"]["agent"]["id"], "words":WORDS}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let question: Value = response.json().await.unwrap();
    assert_eq!(question["target"]["id"], goal["id"]);
    assert_eq!(question["words"]["question"], WORDS);
    assert_eq!(question["waits_on"]["name"], "alice");
    assert_eq!(question["task"], Value::Null);
    server.stop().await;
}

#[tokio::test]
async fn ask_sponsor_hides_task_from_nonmember() {
    let (server, _, agent) = setup().await;
    let bob = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Prepare the draft").await;
    assert_problem(
        ask(&server, &bob, &task, "task_id").await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn ask_sponsor_accepts_waiting_tasks_unpicked_suggestion_author() {
    let (server, _, agent) = suggestion_sponsor_team().await;
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let task = create(&server, &agent, SPACE, "Waiting for a route").await;
    let waiting = call(
        &server,
        &agent,
        "ask_question",
        json!({"task_id":task["task_id"],"question":"Which route?","wait":true}),
    )
    .await;
    assert_eq!(waiting["outcome"], "done");
    let path = format!(
        "{}/{}/suggestions",
        tasks_path(),
        task["key"].as_str().unwrap()
    );
    let response = request(
        &server,
        &bob,
        Method::POST,
        &path,
        json!({"words":"Use the east route"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_problem(
        ask(&server, &carol, &task, "key").await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    let response = ask(&server, &bob, &task, "key").await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let question: Value = response.json().await.unwrap();
    assert_eq!(question["waits_on"]["name"], "alice");
    assert_eq!(question["asker"]["name"], "bob");
    let picked = call(&server, &agent, "list_arrivals", json!({})).await;
    assert!(
        picked["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["kind"] == "suggestion")
    );
    assert_problem(
        ask(&server, &bob, &task, "key").await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    server.stop().await;
}

async fn suggestion_sponsor_team() -> (Server, Value, Value) {
    let server = Server::configured_with_users(
        &[
            ("alice", TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("carol", TEST_PASSWORD),
        ],
        |_| {},
    )
    .await;
    let (server, sponsor, agent) = super::helpers::setup_on(server).await;
    for person in ["bob", "carol"] {
        let response = request(
            &server,
            &sponsor,
            Method::POST,
            &format!("{}/members", namespace_space_path(SPACE)),
            json!({"person": person, "role":"contributor"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    (server, sponsor, agent)
}

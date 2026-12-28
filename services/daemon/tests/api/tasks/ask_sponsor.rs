use chrono::{TimeDelta, Utc};
use lorebay_core::decode_task_id;
use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DeriveIden};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{SPACE, append, create, setup, space_member, tasks_path};
use crate::helpers::{Server, assert_problem, list_page, login, namespace_space_path, request};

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
async fn ask_sponsor_refuses_after_agent_resumes() {
    let (server, sponsor, agent) = setup().await;
    space_member(&server, &sponsor, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let task = create(&server, &agent, SPACE, "Prepare the draft").await;
    mark_quiet(&server, &task).await;
    append(&server, &agent, &task, "Draft ready for editing").await;
    assert_problem(
        ask(&server, &bob, &task, "key").await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn ask_sponsor_refuses_agent() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Prepare the draft").await;
    assert_problem(
        ask(&server, &agent, &task, "key").await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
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

use crate::helpers::done_result;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, list_page, login, millis, request,
    task_key, with_millis,
};

use super::helpers::{SPACE, assert_task_space, create, read, setup, space_member, tasks_path};

#[tokio::test]
async fn change_task_keeps_draft_results_until_finish() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Versioned work").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    assert_unwritten(&server, &person, &path).await;
    let first = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"First headline","body":"First body"}}),
    )
    .await;
    assert_eq!(first["result_version"], 0);
    let second = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"body":"Body only"}}),
    )
    .await;
    assert_eq!(
        second["result"],
        json!({"headline":null,"body":"Body only"})
    );
    assert_eq!(second["result_version"], 0);
    let third = replace(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"Third headline","body":"Third body"}}),
    )
    .await;
    assert_eq!(third["result_version"], 0);
    assert_eq!(
        list_page(&server, &person, &path, &[("include_results", "true")]).await["results"]["items"],
        json!([])
    );
    assert_result_version_malformed(&server, &agent, &task).await;
    let finished = finish_done(&server, &agent, &task, json!({"state":"done"})).await;
    assert_eq!(finished["result_version"], 1);
    assert_eq!(finished["result"], third["result"]);
    let history = list_page(&server, &person, &path, &[("include_results", "true")]).await;
    assert_task_space(&server, &person, &history).await;
    assert_eq!(history["task_id"], task["task_id"]);
    assert_result_history(&history, &finished);
    server.stop().await;
}

#[tokio::test]
async fn finish_task_serializes_concurrent_finishes() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Concurrent work").await;
    let finish_path = format!(
        "{}/{}/finish",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let (left, right) = tokio::join!(
        request(
            &server,
            &agent,
            Method::POST,
            &finish_path,
            json!({"state":"done","result":{"headline":"Left"}})
        ),
        request(
            &server,
            &agent,
            Method::POST,
            &finish_path,
            json!({"state":"done","result":{"headline":"Right"}})
        )
    );
    let (success, conflict) = if left.status() == StatusCode::OK {
        (left, right)
    } else {
        (right, left)
    };
    assert_eq!(success.status(), StatusCode::OK);
    let winner = done_result(success.json::<Value>().await.unwrap());
    assert_eq!(winner["result_version"], 1);
    assert_problem(conflict, StatusCode::CONFLICT, "task.state_invalid").await;
    assert_eq!(read(&server, &person, &task_key(1)).await, winner);
    let history = list_page(
        &server,
        &person,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[("include_results", "true")],
    )
    .await["results"]
        .clone();
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(history["items"][0]["version"], 1);
    assert_eq!(history["items"][0]["result"], winner["result"]);
    server.stop().await;
}

#[tokio::test]
async fn read_task_results_checks_membership_and_history_queries() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared results").await;
    finish_done(
        &server,
        &agent,
        &task,
        json!({"state":"done","result":{"headline":"Shared","body":"Shared body"}}),
    )
    .await;
    let bob = login(&server, "bob").await;
    let viewer = authorize_for(&server, &bob, "Reader").await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    let results = format!("{path}?include_results=true");
    assert_problem(
        request(&server, &bob, Method::GET, &results, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    space_member(&server, &person, Method::POST, "viewer").await;
    join_agent_in_space(&server, &bob, &viewer, server.space_id(), "Reader").await;
    for caller in [&bob, &viewer] {
        let history = list_page(&server, caller, &path, &[("include_results", "true")]).await;
        assert_eq!(
            history["results"]["items"][0]["result"],
            json!({"headline":"Shared","body":"Shared body"})
        );
    }
    let task = call(
        &server,
        &viewer,
        "get_task",
        json!({
            "task_id":task["task_id"],"include_results":true
        }),
    )
    .await;
    let web =
        list_page(&server, &bob, &path, &[("include_results", "true")]).await["results"].clone();
    assert_eq!(
        (&task["results"]["items"], &task["results"]["next_cursor"]),
        (&with_millis(web["items"].clone()), &web["next_cursor"])
    );
    check_history_queries(&server, &viewer).await;
    space_member(&server, &person, Method::DELETE, "").await;
    assert_problem(
        request(&server, &viewer, Method::GET, &results, Value::Null).await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    server.stop().await;
}

fn assert_result_history(history: &Value, finished: &Value) {
    assert_eq!(
        with_millis(history["results"]["items"].clone()),
        json!([
            {"version":1,"result":finished["result"],"person":"alice","agent_name":"Research agent","agent_id":finished["agent_id"],"created_at":millis(&finished["ended_at"])}
        ])
    );
    assert_eq!(history["results"]["next_cursor"], Value::Null);
}

async fn assert_result_version_malformed(server: &Server, agent: &Value, task: &Value) {
    let task_path = format!(
        "{}/{}",
        tasks_path(),
        task["task_id"].as_str().unwrap_or_default()
    );
    let finish_path = format!("{task_path}/finish");
    for (method, target, body) in [
        (
            Method::PATCH,
            task_path.as_str(),
            json!({"result":{"headline":"Rejected"},"result_version":1}),
        ),
        (
            Method::POST,
            finish_path.as_str(),
            json!({"state":"done","result_version":1}),
        ),
    ] {
        assert_problem(
            request(server, agent, method, target, body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
}

async fn finish_done(server: &Server, agent: &Value, task: &Value, body: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/{}/finish",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let finished = done_result(response.json::<Value>().await.unwrap());
    assert_task_space(server, agent, &finished).await;
    assert_eq!(finished["task_id"], task["task_id"]);
    finished
}

async fn replace(server: &Server, agent: &Value, task: &Value, changes: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        changes,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = done_result(response.json::<Value>().await.unwrap());
    assert_task_space(server, agent, &changed).await;
    assert_eq!(changed["task_id"], task["task_id"]);
    changed
}

async fn assert_unwritten(server: &Server, person: &Value, path: &str) {
    assert_eq!(
        list_page(server, person, path, &[("include_results", "true")]).await["results"]["items"],
        json!([])
    );
    let current = read(server, person, &task_key(1)).await;
    assert_eq!(current["result"], Value::Null);
    assert_eq!(current["result_version"], 0);
}

async fn check_history_queries(server: &Server, agent: &Value) {
    let task_id = read(server, agent, &task_key(1)).await["task_id"].clone();
    for query in [
        "include_results=true&include_outline=true",
        "include_results=true&cursor=invalid",
        "include_results=true&limit=0",
    ] {
        assert_problem(
            request(
                server,
                agent,
                Method::GET,
                &format!("{}/{}?{query}", tasks_path(), task_key(1)),
                Value::Null,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for arguments in [
        json!({"include_results":true,"include_outline":true}),
        json!({"include_results":true,"cursor":"invalid"}),
        json!({"include_results":true,"limit":0}),
    ] {
        let mut arguments = arguments;
        arguments["task_id"] = task_id.clone();
        assert_eq!(
            call_error(server, agent, "get_task", arguments).await["code"],
            "validation.failed"
        );
    }
}

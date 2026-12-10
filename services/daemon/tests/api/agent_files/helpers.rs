use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, authorize_for, call, create_space, request, space_path};
use crate::tasks::helpers::{SPACE, create, read, tasks_path};

pub async fn prepare(server: &Server) -> (Value, Value, Value) {
    let person = server.tokens().await;
    create_space(server, &person, "Team", "Shared work").await;
    let agent = authorize_for(server, &person, "Upload agent").await;
    let task = create(server, &agent, SPACE, "File work").await;
    (person, agent, task)
}

pub async fn set_status(server: &Server, tokens: &Value, task: &Value, status: &str) -> Value {
    let task_id = task["task_id"].as_str().unwrap();
    let task = if status == "working" {
        call(
            server,
            tokens,
            "update_task",
            json!({"task_id":task_id,"state":status}),
        )
        .await;
        read(server, tokens, task["key"].as_str().unwrap()).await
    } else {
        let response = request(
            server,
            tokens,
            Method::POST,
            &format!("{}/{task_id}/finish", tasks_path()),
            json!({"state":status}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        response.json::<Value>().await.unwrap()
    };
    assert_eq!(task["state"], status);
    task
}

pub async fn register(server: &Server, agent: &Value, task: &Value) -> Value {
    let response = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"file_name":"report.txt", "summary":"The report"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()["data"].clone()
}

pub async fn registration(
    server: &Server,
    agent: &Value,
    space: &str,
    task: &str,
    body: Value,
) -> Response {
    request(
        server,
        agent,
        Method::POST,
        &format!("{}/tasks/{task}/files", space_path(space)),
        body,
    )
    .await
}

pub async fn complete(server: &Server, agent: &Value, task: &Value, key: &str) -> Response {
    completion(server, agent, SPACE, task["task_id"].as_str().unwrap(), key).await
}

pub async fn completion(
    server: &Server,
    agent: &Value,
    space: &str,
    task: &str,
    key: &str,
) -> Response {
    request(
        server,
        agent,
        Method::POST,
        &format!("{}/tasks/{task}/files/{key}/complete", space_path(space)),
        Value::Null,
    )
    .await
}

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, authorize_for, create_space, namespace_space_path, request};
use crate::tasks::helpers::{SPACE, create};

pub async fn prepare(server: &Server) -> (Value, Value, Value) {
    let person = server.tokens().await;
    create_space(server, &person, "Team", "Shared work").await;
    let agent = authorize_for(server, &person, "Upload agent").await;
    let task = create(server, &agent, SPACE, "File work").await;
    (person, agent, task)
}

pub async fn register(server: &Server, agent: &Value, task: &Value, size: usize) -> Value {
    let response = registration(
        server,
        agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"report.txt", "description":"The report", "size":size}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut store = response.json::<Value>().await.unwrap();
    store["key"] = store["file"]["key"].clone();
    store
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
        &format!("{}/tasks/{task}/upload", namespace_space_path(space)),
        body,
    )
    .await
}

pub async fn complete(server: &Server, agent: &Value, store: &Value) -> Response {
    server
        .client
        .post(format!(
            "{}&sent={}",
            store["upload"].as_str().unwrap(),
            store["declared_size"]
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

pub async fn content(server: &Server, caller: &Value, store: &Value) -> Response {
    server
        .client
        .get(
            store["upload"]
                .as_str()
                .unwrap()
                .split('?')
                .next()
                .unwrap()
                .replace("/upload", "/content"),
        )
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

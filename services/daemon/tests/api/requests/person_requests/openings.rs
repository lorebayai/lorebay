use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Server, TEST_PASSWORD, TEST_USERNAME, authorize_for, call, list_page, login, namespace_path,
    request,
};
use crate::tasks::helpers::create;

#[tokio::test]
async fn get_namespace_task_hides_private_space_and_refuses_unreleased_opening() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["opened_signal"] = json!(false);
    })
    .await;
    let cli = server.tokens().await;
    let other = login(&server, "bob").await;
    // Only an agent creates a task.
    let agent = authorize_for(&server, &cli, "Harbor").await;
    let space = json!({"name":"Plans","visibility":"private"});
    let space = call(&server, &agent, "create_space", space).await;
    let space = space["space"]["id"].as_str().unwrap();
    let task = create(&server, &agent, space, "Harbor dredging").await;
    let id = task["task_id"].as_str().unwrap();
    let path = namespace_path(&format!("/tasks/{id}"));

    assert_eq!(list_page(&server, &cli, &path, &[]).await["task_id"], id);
    let outsider = request(&server, &other, Method::GET, &path, Value::Null).await;
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    let opening = format!("{path}?opening={}", Uuid::now_v7());
    let refused = request(&server, &cli, Method::GET, &opening, Value::Null).await;
    assert_eq!(refused.status(), StatusCode::NOT_IMPLEMENTED);
    server.stop().await;
}

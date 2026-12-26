use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::agents::agent_files::helpers::{complete, register};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, authorize_for, call, call_error,
    create_password_session_for, done_result, login, millis, namespace_path, request, task_key,
    upload_ok, web_page, without_marks,
};

use super::helpers::{SPACE, append, create, outline, read, setup, space_member, tasks_path};

/// Bob joins the team, and Bob's agent works on a task Alice can read.
async fn work_by_bobs_agent() -> (Server, Value, Value) {
    let (server, alice, _) = setup().await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Claude Code").await;
    let task = create(&server, &agent, SPACE, "Shared work").await;
    append(&server, &agent, &task, "First step").await;
    let id = read(&server, &alice, &task_key(1)).await["person_id"].clone();
    (server, alice, json!({"id":id,"name":"bob"}))
}

#[tokio::test]
async fn hears_next_chat_is_given_to_the_sponsor() {
    let (server, _, _) = work_by_bobs_agent().await;
    let web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let task = web_page(
        &server,
        &web,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[],
    )
    .await;
    let id = task["task_id"].as_str().unwrap();
    let by_id = web_page(&server, &web, &namespace_path(&format!("/tasks/{id}")), &[]).await;
    assert_eq!(task["hears_next_chat"], true, "{task}");
    assert_eq!(by_id["hears_next_chat"], true, "{by_id}");
    server.stop().await;
}

#[tokio::test]
async fn hears_next_chat_is_omitted_for_another_person() {
    let (server, _, _) = work_by_bobs_agent().await;
    let web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let task = web_page(
        &server,
        &web,
        &format!("{}/{}", tasks_path(), task_key(1)),
        &[],
    )
    .await;
    assert!(task.get("hears_next_chat").is_none(), "{task}");
    server.stop().await;
}

#[tokio::test]
async fn task_answers_give_agent_person_beside_bare_name() {
    let (server, _, sponsor) = work_by_bobs_agent().await;
    let path = format!("{}/{}", tasks_path(), task_key(1));
    for reader in [TEST_USERNAME, "bob"] {
        let web = create_password_session_for(&server, reader, DEVICE_A).await;
        let row = web_page(&server, &web, &tasks_path(), &[]).await["items"][0].clone();
        let page = web_page(&server, &web, &path, &[]).await;
        let history = web_page(&server, &web, &format!("{path}/history"), &[]).await;
        let checkpoint = history["items"][0].clone();
        let names = [
            &row["agent_name"],
            &page["agent_name"],
            &checkpoint["agent"]["name"],
        ];
        assert_eq!(names, ["Claude Code"; 3]);
        for answer in [row, page, checkpoint] {
            assert_eq!(answer["agent_sponsor"], sponsor, "{answer}");
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn task_answers_keep_removed_person_beside_agent_name() {
    let (server, _, sponsor) = work_by_bobs_agent().await;
    let directory = server.stop().await;
    let users = [(TEST_USERNAME, TEST_PASSWORD)];
    let server = Server::restart_with_users(directory, &users).await;
    let web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let people = web_page(&server, &web, &namespace_path("/people"), &[]).await;
    assert_eq!(people["items"].as_array().unwrap().len(), 1, "{people}");
    let row = web_page(&server, &web, &tasks_path(), &[]).await["items"][0].clone();
    assert_eq!(row["agent_sponsor"], sponsor, "{row}");
    server.stop().await;
}

#[tokio::test]
async fn get_task_preserves_writer_after_refused_takeover_and_person_cancel() {
    let (server, person, agent) = setup().await;
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    let task = create(&server, &agent, SPACE, "Shared work").await;
    let original = read(&server, &person, &task_key(1)).await;
    assert_actor(&original, Some("Research agent"));
    assert_eq!(original["state_changed_at"], original["created_at"]);
    let first = append(&server, &agent, &task, "First step").await;
    let registered = register(&server, &agent, &task, 12).await;
    upload_ok(&server, &agent, &registered, "First report").await;
    let refused = call_error(
        &server,
        &peer,
        "claim_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(refused["code"], "task.held");
    let held = read(&server, &person, &task_key(1)).await;
    assert_eq!(held["holder_id"], original["holder_id"]);
    let second = append(&server, &agent, &task, "Second step").await;
    complete_ok(&server, &agent, &task, &registered).await;
    let other = register(&server, &agent, &task, 13).await;
    upload_ok(&server, &agent, &other, "Second report").await;
    complete_ok(&server, &agent, &task, &other).await;
    let changed = wait_for_review(&server, &agent, &task).await;
    assert_eq!(
        json!([first["checkpoint"]["agent"], second["checkpoint"]["agent"]]),
        json!([{"id":original["holder_id"],"name":"Research agent"},{"id":held["holder_id"],"name":"Research agent"}])
    );
    let checkpoints = json!([first["checkpoint"], second["checkpoint"]]);
    assert_eq!(outline(&server, &person, &task_key(1)).await, checkpoints);
    let fetched = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"],"include_outline":true}),
    )
    .await;
    assert_eq!(
        fetched["outline"]["items"],
        without_marks(json!([second["checkpoint"], first["checkpoint"]]))
    );
    assert_latest_report(&fetched, &registered["file"]["id"]);
    super::helpers::abandon(&server, &task).await;
    let canceled = cancel_task(&server, &person, &task).await;
    assert_actor(&canceled, None);
    assert_eq!(canceled["state_changed_at"], canceled["ended_at"]);
    let canceled_at = canceled["state_changed_at"].as_str().unwrap();
    assert!(canceled_at >= changed["state_changed_at"].as_str().unwrap());
    assert_peer_reads_canceled_task(&server, &peer, &task, &canceled).await;
    assert_eq!(
        super::helpers::without_next_chat_hint(read(&server, &person, &task_key(1)).await),
        canceled
    );
    server.stop().await;
}

async fn assert_peer_reads_canceled_task(
    server: &Server,
    peer: &Value,
    task: &Value,
    canceled: &Value,
) {
    let mut fetched = call(server, peer, "get_task", json!({"task_id":task["task_id"]})).await;
    fetched.as_object_mut().unwrap().remove("news");
    assert_eq!(fetched, without_marks(canceled.clone()));
}

fn assert_latest_report(task: &Value, file_id: &Value) {
    let files = task["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["id"], *file_id);
    assert_eq!(files[0]["version"], 2);
    assert_eq!(files[0]["agent_name"], "Research agent");
}

fn assert_actor(task: &Value, agent: Option<&str>) {
    assert_eq!(task["state_changed_by"], "alice");
    assert_eq!(task["state_changed_agent_name"], json!(agent));
    assert!(millis(&task["state_changed_at"]).as_i64().unwrap() > 0);
}

async fn complete_ok(server: &Server, agent: &Value, _task: &Value, registered: &Value) {
    let response = complete(server, agent, registered).await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn wait_for_review(server: &Server, peer: &Value, task: &Value) -> Value {
    call(
        server,
        peer,
        "ask_question", json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":call(server, peer, "list_spaces", json!({})).await["items"][0]["caller_person_id"],"question":"Review?","wait":true}),
    )
    .await;
    let changed = call(server, peer, "get_task", json!({"task_id":task["task_id"]})).await;
    assert_actor(&changed, Some("Research agent"));
    let repeated = call(
        server,
        peer,
        "change_task",
        json!({"task_id":task["task_id"],"title":"Continued research"}),
    )
    .await;
    assert_eq!(repeated["state_changed_at"], changed["state_changed_at"]);
    changed
}

async fn cancel_task(server: &Server, person: &Value, task: &Value) -> Value {
    let response = request(
        server,
        person,
        Method::POST,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Review stopped", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    done_result(response.json::<Value>().await.unwrap())
}

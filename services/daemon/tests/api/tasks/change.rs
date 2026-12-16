use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::idempotency;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use api_helpers::{
    Server, TEST_PASSWORD, assert_problem, authorize_for, call, create_space, decode_claims,
    list_page, login, millis, namespace_space_path, request, task_key,
};

use super::helpers::{
    SPACE, append, checkpoint_request, create, outline, plan, read, setup, space_member, tasks_path,
};

#[tokio::test]
async fn change_task_sets_end_time_and_persists_done() {
    let (server, person, agent) = setup().await;
    let created = create(&server, &agent, SPACE, "Original").await;
    let original = read(&server, &person, &task_key(1)).await;
    for state in ["failed", "canceled"] {
        for (reason, code) in [
            ("Bad\0reason", "invalid"),
            ("<!-- hidden -->", "required"),
            (" \u{200B} ", "required"),
        ] {
            let problem = assert_problem(
                change_request(
                    &server,
                    &agent,
                    SPACE,
                    created["task_id"].as_str().unwrap(),
                    json!({"state":state,"state_reason":reason}),
                )
                .await,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await;
            assert_eq!(problem["errors"][0]["field"], "reason");
            let detail = problem["errors"][0]["detail"].as_str().unwrap();
            assert_eq!(problem["errors"][0]["code"], code);
            if code == "invalid" {
                assert!(detail.contains("NUL bytes") && detail.contains("2000"));
            } else {
                assert_eq!(detail, "Must not be empty.");
            }
            assert_eq!(read(&server, &person, &task_key(1)).await, original);
        }
    }
    change(&server, &agent, &created, json!({"title":"Revised #K-999"})).await;
    let done = change(&server, &agent, &created, json!({"state":"done"})).await;
    assert!(done["ended_at"].as_str().unwrap() >= original["started_at"].as_str().unwrap());
    assert_eq!(done["state"], "done");
    assert_eq!(done["title"], "Revised #K-999");
    assert!(done["holder"].is_null());
    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    assert_eq!(read(&server, &person, &task_key(1)).await, done);
    server.stop().await;
}

#[tokio::test]
async fn change_task_replaces_result_and_updates_last_activity() {
    let (server, person, agent) = setup().await;
    let first = create(&server, &agent, SPACE, "First").await;
    sleep(Duration::from_millis(2)).await;
    let second = create(&server, &agent, SPACE, "Second").await;
    let before = list_page(&server, &person, &tasks_path(), &[]).await;
    assert_eq!(before["items"][0]["key"], second["key"]);
    let original = read(&server, &person, &task_key(1)).await;
    sleep(Duration::from_millis(2)).await;
    let mut changed = change(
        &server,
        &agent,
        &first,
        json!({"result":"# Findings\nFirst \u{202E}result\u{202C}<!-- hidden --> with #K-999 שלום\u{200F} می\u{200C}خواهم 👨‍👩‍👧"}),
    )
    .await;
    let mut expected = original.clone();
    expected["result"] =
        json!("# Findings\nFirst result with #K-999 שלום\u{200F} می\u{200C}خواهم 👨‍👩‍👧");
    expected["result_version"] = json!(1);
    expected["last_activity_at"] = changed["last_activity_at"].clone();
    assert_eq!(
        changed.as_object_mut().unwrap().remove("removed"),
        Some(json!([
            "Hidden text removed from T-1's result: 2 bidirectional controls, 1 HTML comment."
        ]))
    );
    assert_eq!(changed, expected);
    assert!(changed["last_activity_at"].as_str() > before["items"][0]["last_activity_at"].as_str());
    let query = [("group", "working"), ("limit", "1")];
    let after = list_page(&server, &person, &tasks_path(), &query).await;
    assert_eq!(after["items"][0]["key"], first["key"]);
    assert_eq!(
        after["items"][0]["last_activity_at"],
        changed["last_activity_at"]
    );
    let cursor = after["next_cursor"].as_str().unwrap();
    let tail = list_page(&server, &person, &tasks_path(), &[("cursor", cursor)]).await;
    assert_eq!(tail["items"][0]["key"], second["key"]);
    assert!(tail["next_cursor"].is_null());
    sleep(Duration::from_millis(2)).await;
    let replaced = change(
        &server,
        &agent,
        &first,
        json!({"result":"Replacement Markdown **result**", "result_version":1}),
    )
    .await;
    expected["result"] = json!("Replacement Markdown **result**");
    expected["result_version"] = json!(2);
    expected["last_activity_at"] = replaced["last_activity_at"].clone();
    expected["state_changed_at"] = replaced["state_changed_at"].clone();
    assert_eq!(replaced, expected);
    assert!(replaced["last_activity_at"].as_str() > changed["last_activity_at"].as_str());
    assert_result_edits(&server, &agent, &first, expected).await;
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_refuses_when_task_is_done() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Paused work").await;
    append(&server, &agent, &task, "Before ending").await;
    let checkpoints = outline(&server, &person, &task_key(1)).await;
    let ended = change(&server, &agent, &task, json!({"state":"done"})).await;
    let refusal = assert_problem(
        checkpoint_request(
            &server,
            &agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            "Rejected checkpoint",
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    assert_eq!(
        refusal["detail"],
        "Operation is not allowed while the task is done; create a new task"
    );
    assert_eq!(outline(&server, &person, &task_key(1)).await, checkpoints);
    assert_eq!(read(&server, &person, &task_key(1)).await, ended);
    server.stop().await;
}

#[tokio::test]
async fn cancel_task_fails_without_claim_or_reopen_hint_when_task_is_done() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let bob_task = create(&server, &bob_agent, SPACE, "Bob finished task").await;
    let done = change(&server, &bob_agent, &bob_task, json!({"state":"done"})).await;
    space_member(&server, &person, Method::DELETE, "").await;
    let refusal = assert_problem(
        change_request(
            &server,
            &person,
            SPACE,
            bob_task["task_id"].as_str().unwrap(),
            json!({"state":"canceled", "state_reason":"No longer needed"}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    assert_eq!(
        refusal["detail"],
        "Operation is not allowed while the task is done; a finished task cannot be canceled"
    );
    assert_eq!(read(&server, &person, &task_key(1)).await, done);
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_fails_with_state_hint_for_planned_and_final_tasks() {
    let (server, person, agent) = setup().await;
    let parent = create(&server, &agent, SPACE, "Planning work").await;
    let planned = plan(&server, &agent, &parent, "Planned work").await;
    assert_checkpoint_refused(
        &server,
        &person,
        &agent,
        &planned,
        "Operation is not allowed while the task is planned; claim it first",
    )
    .await;
    assert_eq!(
        read(&server, &person, &task_key(2)).await["state"],
        "planned"
    );
    for state in ["failed", "canceled"] {
        assert_final_task_writes_refused(&server, &person, &agent, state).await;
    }
    server.stop().await;
}

async fn assert_checkpoint_refused(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    expected_title: &str,
) {
    let refusal = assert_problem(
        checkpoint_request(
            server,
            agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            "Refused checkpoint",
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    assert_eq!(refusal["detail"], expected_title);
    assert_eq!(
        outline(server, person, task["key"].as_str().unwrap()).await,
        json!([])
    );
}

async fn assert_final_task_writes_refused(
    server: &Server,
    person: &Value,
    agent: &Value,
    state: &str,
) {
    let task = create(server, agent, SPACE, "Final work").await;
    let final_task = change(
        server,
        agent,
        &task,
        json!({"state":state, "state_reason":"Stopped"}),
    )
    .await;
    let expected = format!("Operation is not allowed while the task is {state}; create a new task");
    assert_checkpoint_refused(server, person, agent, &task, &expected).await;
    let update_refusal = assert_problem(
        change_request(
            server,
            agent,
            SPACE,
            task["task_id"].as_str().unwrap(),
            json!({"result":"Forbidden change"}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.state_invalid",
    )
    .await;
    assert_eq!(update_refusal["detail"], expected);
    assert_eq!(
        read(server, person, task["key"].as_str().unwrap()).await,
        final_task
    );
}

#[tokio::test]
async fn change_task_fails_when_task_belongs_to_another_party() {
    let (server, person, owner_agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    create_space(&server, &bob, "Bob only").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let alice_task = create(&server, &owner_agent, SPACE, "Alice task").await;
    let bob_task = create(&server, &bob_agent, SPACE, "Bob task").await;
    for tokens in [&bob, &bob_agent] {
        for changes in [
            json!({"title":"Forbidden"}),
            json!({"state":"done"}),
            json!({"state":"canceled", "state_reason":"Forbidden"}),
            json!({"result":"Forbidden"}),
        ] {
            assert_change_denied(&server, tokens, &alice_task, changes).await;
        }
    }
    for role in ["contributor", "admin"] {
        space_member(&server, &person, Method::PATCH, role).await;
        assert_change_denied(&server, &bob_agent, &alice_task, json!({"state":"done"})).await;
    }
    assert_change_denied(&server, &owner_agent, &bob_task, json!({"state":"done"})).await;
    space_member(&server, &person, Method::DELETE, "").await;
    for tokens in [&bob, &bob_agent] {
        for task in [&alice_task, &bob_task] {
            assert_task_hidden(&server, tokens, task).await;
        }
    }
    assert_eq!(
        read(&server, &person, &task_key(1)).await["state"],
        "working"
    );
    assert_eq!(
        read(&server, &person, &task_key(2)).await["state"],
        "canceled"
    );
    assert_eq!(
        read(&server, &person, &task_key(2)).await["state_reason"],
        "disconnected by Lorebay"
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_fails_when_path_names_no_task_of_space() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Original").await;
    let original = read(&server, &person, &task_key(1)).await;
    create_space(&server, &person, "Other").await;
    let id = task["task_id"].as_str().unwrap();
    let uppercase = id.to_uppercase();
    let mut expected = None;
    for tokens in [&person, &agent] {
        for (space, id) in [
            (SPACE, "unknown"),
            (SPACE, uppercase.as_str()),
            ("other", id),
        ] {
            let error = assert_problem(
                change_request(&server, tokens, space, id, json!({"state":"done"})).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
            if let Some(expected) = &expected {
                assert_eq!(&error, expected);
            } else {
                expected = Some(error);
            }
        }
    }
    assert_eq!(read(&server, &person, &task_key(1)).await, original);
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn cancel_task_requires_abandonment_and_confirmation_for_admin() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    space_member(&server, &person, Method::PATCH, "admin").await;
    let alice_task = create(&server, &agent, SPACE, "Alice task").await;
    let bob_task = create(&server, &bob_agent, SPACE, "Bob task").await;
    let alice_original = read(&server, &person, &task_key(1)).await;
    let bob_original = read(&server, &person, &task_key(2)).await;
    let cancel_path = format!(
        "{}/{}/cancel",
        tasks_path(),
        alice_task["task_id"].as_str().unwrap()
    );
    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &cancel_path,
            json!({"reason":"Stopped","confirm":true}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.not_abandoned",
    )
    .await;
    super::helpers::abandon(&server, &alice_task).await;
    let preview = assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &cancel_path,
            json!({"reason":"Stopped"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(
        preview["preview"][0]
            .as_str()
            .unwrap()
            .contains("cannot stop its agent")
    );
    assert_eq!(
        read(&server, &person, &task_key(1)).await["state"],
        "working"
    );
    let ended = change(
        &server,
        &bob,
        &alice_task,
        json!({"state":"canceled", "state_reason":"Stopped by admin password=secret12", "confirm":true}),
    )
    .await;
    let mut expected = alice_original;
    expected["state_reason"] = json!("Stopped by admin password=[secret removed by Lorebay]");
    expected["state"] = json!("canceled");
    expected["group"] = json!("canceled");
    expected["claim"] = Value::Null;
    expected["flags"] = json!([]);
    expected["holder"] = Value::Null;
    expected["holder_id"] = Value::Null;
    expected["ended_at"] = ended["ended_at"].clone();
    expected["state_changed_by"] = json!("bob");
    expected["state_changed_agent_name"] = Value::Null;
    expected["state_changed_agent_id"] = Value::Null;
    expected["state_changed_at"] = ended["ended_at"].clone();
    assert!(millis(&ended["ended_at"]).as_i64().unwrap() > 0);
    expected["removed"] = json!(["1 secret removed from T-1's cancel reason; rotate it."]);
    assert_eq!(ended, expected);
    expected.as_object_mut().unwrap().remove("removed");
    assert_eq!(read(&server, &person, &task_key(1)).await, expected);
    super::helpers::abandon(&server, &bob_task).await;
    let ended = change(
        &server,
        &person,
        &bob_task,
        json!({"state":"canceled", "state_reason":"Stopped by owner", "confirm":true}),
    )
    .await;
    let mut expected = bob_original;
    expected["state_reason"] = json!("Stopped by owner");
    expected["state"] = json!("canceled");
    expected["group"] = json!("canceled");
    expected["claim"] = Value::Null;
    expected["flags"] = json!([]);
    expected["holder"] = Value::Null;
    expected["holder_id"] = Value::Null;
    expected["ended_at"] = ended["ended_at"].clone();
    expected["state_changed_by"] = json!("alice");
    expected["state_changed_agent_name"] = Value::Null;
    expected["state_changed_agent_id"] = Value::Null;
    expected["state_changed_at"] = ended["ended_at"].clone();
    assert!(millis(&ended["ended_at"]).as_i64().unwrap() > 0);
    assert_eq!(ended, expected);
    let task = create(&server, &agent, SPACE, "Keyed administrative cancel").await;
    super::helpers::abandon(&server, &task).await;
    let path = format!(
        "{}/{}/cancel",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let (_, key) = idempotency::replay(
        &server,
        &bob,
        (Method::POST, &path),
        (
            json!({"reason":"Administrative cancel", "confirm":true}),
            None,
        ),
        StatusCode::OK,
    )
    .await;
    space_member(&server, &person, Method::PATCH, "contributor").await;
    assert_problem(
        idempotency::send(
            &server,
            &bob,
            (Method::POST, &path, &key),
            json!({"reason":"Administrative cancel", "confirm":true}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let parent = create(&server, &agent, SPACE, "Return parent").await;
    let returned = plan(&server, &agent, &parent, "Cross-sponsor return").await;
    call(
        &server,
        &bob_agent,
        "claim_task",
        json!({"task_id":returned["task_id"]}),
    )
    .await;
    super::helpers::expire_claim(&server, &returned, Duration::from_secs(86_460)).await;
    timeout(Duration::from_secs(35), async {
        loop {
            if read(&server, &person, returned["key"].as_str().unwrap()).await["state"] == "planned"
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let path = format!("{}/{}", tasks_path(), returned["task_id"].as_str().unwrap());
    assert_problem(
        idempotency::send(
            &server,
            &bob_agent,
            (Method::PATCH, &path, &uuid::Uuid::now_v7().to_string()),
            json!({"title":"Late write"}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.claim_lapsed",
    )
    .await;
    space_member(&server, &person, Method::DELETE, "").await;
    server.stop().await;
}

#[tokio::test]
async fn change_task_fails_when_admin_edits_another_persons_title() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    space_member(&server, &person, Method::PATCH, "admin").await;
    let alice_task = create(&server, &agent, SPACE, "Original").await;
    let bob_task = create(&server, &bob_agent, SPACE, "Original").await;
    for (tokens, task) in [(&bob, &alice_task), (&person, &bob_task)] {
        for changes in [
            json!({"title":"Forbidden"}),
            json!({"result":"Forbidden"}),
            json!({"state":"done"}),
            json!({"state":"done","result":""}),
            json!({"state":"done","result":"Forbidden"}),
        ] {
            assert_change_denied(&server, tokens, task, changes).await;
        }
        change(
            &server,
            tokens,
            task,
            json!({"state":"canceled", "state_reason":"Stopped"}),
        )
        .await;
        for changes in [json!({"title":"Forbidden"}), json!({"result":"Forbidden"})] {
            assert_change_denied(&server, tokens, task, changes).await;
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn change_task_fails_when_person_became_viewer() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Bob task").await;
    change(&server, &agent, &task, json!({"result":"Existing result"})).await;
    space_member(&server, &person, Method::PATCH, "viewer").await;
    for tokens in [&bob, &agent] {
        for changes in [
            json!({"title":"Forbidden"}),
            json!({"state":"done"}),
            json!({"result":""}),
        ] {
            assert_change_denied(&server, tokens, &task, changes).await;
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn change_task_fails_when_no_field_is_given() {
    let server = Server::executable().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Research agent").await;
    let task = create(&server, &agent, SPACE, "Original").await;
    let original = read(&server, &person, &task_key(1)).await;
    for (body, field, code) in [
        (json!({}), "body", "required"),
        (json!({"title":""}), "title", "required"),
        (json!({"title":"  "}), "title", "required"),
        (json!({"title":"x".repeat(201)}), "title", "too_long"),
        (json!({"title":"\u{4e2d}".repeat(201)}), "title", "too_long"),
        (json!({"result":"x".repeat(100_001)}), "result", "too_long"),
        (
            json!({"title":"Uncommitted","result":"\u{4e2d}".repeat(100_001)}),
            "result",
            "too_long",
        ),
    ] {
        let error = assert_problem(
            change_request(
                &server,
                &agent,
                SPACE,
                task["task_id"].as_str().unwrap(),
                body,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["code"], code);
        assert_eq!(read(&server, &person, &task_key(1)).await, original);
    }
    for body in [json!({"title":null}), json!({"result":null})] {
        assert_problem(
            change_request(
                &server,
                &agent,
                SPACE,
                task["task_id"].as_str().unwrap(),
                body,
            )
            .await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
        assert_eq!(read(&server, &person, &task_key(1)).await, original);
    }
    assert_task_text_limits(&server, &agent, &task).await;
    server.stop().await;
}

async fn change_request(
    server: &Server,
    tokens: &Value,
    space: &str,
    id: &str,
    changes: Value,
) -> Response {
    let path = format!("{}/tasks/{id}", namespace_space_path(space));
    let (method, path, body) = match changes["state"].as_str() {
        Some("done" | "failed") => (Method::POST, format!("{path}/finish"), finish(changes)),
        Some("canceled") => (
            Method::POST,
            format!("{path}/cancel"),
            json!({"reason":changes["state_reason"], "confirm":changes["confirm"].as_bool().unwrap_or(false)}),
        ),
        _ => (Method::PATCH, path, changes),
    };
    request(server, tokens, method, &path, body).await
}

fn finish(mut changes: Value) -> Value {
    let fields = changes.as_object_mut().unwrap();
    if let Some(reason) = fields.remove("state_reason") {
        fields.insert("reason".to_owned(), reason);
    }
    changes
}

async fn change(server: &Server, tokens: &Value, task: &Value, changes: Value) -> Value {
    let key = task["key"].as_str().unwrap();
    let response = change_request(server, tokens, SPACE, key, changes).await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = done_result(response.json::<Value>().await.unwrap());
    let mut stored = changed.clone();
    stored.as_object_mut().unwrap().remove("removed");
    assert_eq!(read(server, tokens, key).await, stored);
    changed
}

async fn assert_change_denied(server: &Server, tokens: &Value, task: &Value, changes: Value) {
    let original = read(server, tokens, task["key"].as_str().unwrap()).await;
    let (status, code) = if decode_claims(tokens["access_token"].as_str().unwrap())["kind"]
        == "agent_sign_in"
        && matches!(original["state"].as_str(), Some("working" | "waiting"))
    {
        (StatusCode::CONFLICT, "task.not_holder")
    } else {
        (StatusCode::FORBIDDEN, "access.role_not_allowed")
    };
    let problem = assert_problem(
        change_request(
            server,
            tokens,
            SPACE,
            task["task_id"].as_str().unwrap(),
            changes,
        )
        .await,
        status,
        code,
    )
    .await;
    assert!(problem.get("errors").is_none());
    assert_eq!(
        read(server, tokens, task["key"].as_str().unwrap()).await,
        original
    );
}

async fn assert_task_hidden(server: &Server, tokens: &Value, task: &Value) {
    for (path_space, missing_space, code) in [
        ("bob-only", "bob-only", "not_found.generic"),
        (SPACE, "missing", "not_found.generic"),
    ] {
        let missing = assert_problem(
            change_request(
                server,
                tokens,
                missing_space,
                "unknown",
                json!({"state":"done"}),
            )
            .await,
            StatusCode::NOT_FOUND,
            code,
        )
        .await;
        let removed_agent = path_space == SPACE
            && decode_claims(tokens["access_token"].as_str().unwrap())["kind"] == "agent_sign_in";
        let (status, code) = if removed_agent {
            (StatusCode::FORBIDDEN, "space.sponsor_removed")
        } else {
            (StatusCode::NOT_FOUND, code)
        };
        let refused = assert_problem(
            change_request(
                server,
                tokens,
                path_space,
                task["task_id"].as_str().unwrap(),
                json!({"state":"done"}),
            )
            .await,
            status,
            code,
        )
        .await;
        if removed_agent {
            assert!(refused["detail"].as_str().unwrap().contains("Team"));
        } else {
            assert_eq!(refused, missing);
        }
    }
}

async fn assert_task_text_limits(server: &Server, agent: &Value, task: &Value) {
    let title = "\u{4e2d}".repeat(200);
    let result = "\u{4e2d}".repeat(100_000);
    change(server, agent, task, json!({"title":title,"result":result})).await;
    let changed = change(server, agent, task, json!({"state":"done"})).await;
    assert_eq!(changed["title"], title);
    assert_eq!(changed["result"], result);
    assert_eq!(changed["state"], "done");
    assert!(millis(&changed["ended_at"]).as_i64().unwrap() > 0);
    assert_eq!(
        change(
            server,
            agent,
            task,
            json!({"result":"  ", "result_version":1})
        )
        .await["result"],
        "  "
    );
    assert_eq!(
        change(server, agent, task, json!({"result":"","result_version":2})).await["result"],
        ""
    );
}

async fn assert_result_edits(server: &Server, agent: &Value, task: &Value, mut expected: Value) {
    let cleared = change(server, agent, task, json!({"result":"","result_version":2})).await;
    expected["result"] = json!("");
    expected["result_version"] = json!(3);
    expected["last_activity_at"] = cleared["last_activity_at"].clone();
    assert_eq!(cleared, expected);
    assert_eq!(outline(server, agent, &task_key(1)).await, json!([]));
    let changed = change(server, agent, task,
        json!({"title":"password=secret12", "result":format!("-----BEGIN {}-----\nprivate material\n-----END PRIVATE KEY-----", "PRIVATE KEY"), "result_version":3})).await;
    assert_eq!(changed["title"], "password=[secret removed by Lorebay]");
    assert_eq!(changed["result"], "[secret removed by Lorebay]");
    assert_eq!(
        changed["removed"],
        json!([
            "1 secret removed from T-1's title; rotate it.",
            "1 secret removed from T-1's result; rotate it."
        ])
    );
    let response = request(
        server,
        agent,
        Method::GET,
        &format!(
            "{}/{}?include_results=true",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    let saved = response.json::<Value>().await.unwrap();
    assert_eq!(saved["result"], "[secret removed by Lorebay]");
    assert_eq!(
        saved["results"]["items"][0]["result"],
        "[secret removed by Lorebay]"
    );
    assert_eq!(
        saved["results"]["items"][3]["result"],
        "# Findings\nFirst result with #K-999 שלום\u{200F} می\u{200C}خواهم 👨‍👩‍👧"
    );
    assert!(saved.get("removed").is_none());
    let failed = change(
        server,
        agent,
        task,
        json!({"state":"failed", "state_reason":"password=secret12"}),
    )
    .await;
    assert_eq!(
        failed["state_reason"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(
        failed["removed"],
        json!(["1 secret removed from T-1's failure reason; rotate it."])
    );
}

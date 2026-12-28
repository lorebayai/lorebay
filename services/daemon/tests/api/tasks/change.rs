use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::idempotency;
use chrono::DateTime;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use api_helpers::{
    Server, TEST_PASSWORD, assert_problem, authorize_for, create_space, decode_claims, login,
    millis, namespace_space_path, request, task_key,
};

use super::helpers::{
    SPACE, append, checkpoint_request, create, outline, plan, read, setup, space_member, tasks_path,
};

#[tokio::test]
async fn change_task_sets_end_time_and_persists_done() {
    let (server, person, agent) = setup().await;
    let created = create(&server, &agent, SPACE, "Original").await;
    let original = read(&server, &person, &task_key(1)).await;
    assert_ending_reason_validation(&server, &person, &agent, &created, &original).await;
    assert_finish_validation(&server, &person, &agent, &created, &original).await;
    change(&server, &agent, &created, json!({"title":"Revised #K-999"})).await;
    let mut done = change(
        &server,
        &agent,
        &created,
        json!({"state":"done","result":{"headline":"Finished","next":"Findings"}}),
    )
    .await;
    done.as_object_mut().unwrap().remove("say");
    assert!(done["ended_at"].as_str().unwrap() >= original["started_at"].as_str().unwrap());
    assert_eq!(done["state"], "done");
    assert_eq!(done["title"], "Revised #K-999");
    assert_eq!(
        done["result"],
        json!({
            "headline":"Finished",
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"Findings",
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    assert_eq!(done["result_version"], 1);
    assert!(done["holder"].is_null());
    let failed = assert_failed_ending(&server, &agent).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    assert_eq!(
        super::helpers::without_reader_hints(read(&server, &person, &task_key(1)).await),
        done
    );
    assert_eq!(
        super::helpers::without_reader_hints(read(&server, &person, &task_key(2)).await),
        failed
    );
    server.stop().await;
}

async fn assert_ending_reason_validation(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let id = task["task_id"].as_str().unwrap_or_default();
    for state in ["failed", "canceled"] {
        for (reason, code) in [
            ("Bad\0reason", "invalid"),
            ("<!-- hidden -->", "required"),
            (" \u{200B} ", "required"),
        ] {
            let problem = assert_problem(
                change_request(
                    server,
                    agent,
                    SPACE,
                    id,
                    json!({"state":state,"state_reason":reason}),
                )
                .await,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await;
            assert_eq!(
                problem["errors"][0]["field"],
                if state == "failed" {
                    "reason"
                } else {
                    "reason.words"
                }
            );
            let detail = problem["errors"][0]["detail"].as_str().unwrap_or_default();
            assert_eq!(problem["errors"][0]["code"], code);
            if code == "invalid" {
                assert_eq!(detail, "Must not contain NUL bytes.");
            } else {
                assert_eq!(detail, "Must not be empty.");
            }
            assert_eq!(&read(server, person, &task_key(1)).await, original);
        }
    }
}

async fn assert_finish_validation(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let id = task["task_id"].as_str().unwrap_or_default();
    for (body, field, code) in [
        (json!({"state":"done"}), "result.headline", "required"),
        (
            json!({"state":"done","result":{"headline":"Done"},"tried":"Checked"}),
            "tried",
            "invalid",
        ),
        (json!({"state":"failed"}), "reason", "required"),
    ] {
        let problem = assert_problem(
            change_request(server, agent, SPACE, id, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert_eq!(problem["errors"][0]["code"], code);
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
}

async fn assert_failed_ending(server: &Server, agent: &Value) -> Value {
    let failed_task = create(server, agent, SPACE, "Failing").await;
    let failed = change(
        server,
        agent,
        &failed_task,
        json!({
            "state":"failed",
            "state_reason":"Blocked on credentials",
            "tried":"Checked workspace env",
            "needs":"API token",
            "next":"Provide token and retry"
        }),
    )
    .await;
    assert_eq!(
        failed["failure"],
        json!({
            "reason":"Blocked on credentials",
            "reason_code":null,
            "reason_values":null,
            "source":"agent",
            "tried":"Checked workspace env",
            "needs":"API token",
            "next":"Provide token and retry"
        })
    );
    failed
}

#[tokio::test]
async fn add_checkpoint_refuses_when_task_is_done() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Paused work").await;
    append(&server, &agent, &task, "Before ending").await;
    let checkpoints = outline(&server, &person, &task_key(1)).await;
    let mut ended = change(
        &server,
        &agent,
        &task,
        json!({"state":"done","result":{"headline":"Done"}}),
    )
    .await;
    ended.as_object_mut().unwrap().remove("say");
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
    assert_eq!(
        super::helpers::without_reader_hints(read(&server, &person, &task_key(1)).await),
        ended
    );
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_fails_with_state_hint_when_task_is_planned() {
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

#[tokio::test]
async fn task_writes_say_how_task_ended_when_it_failed_or_was_canceled() {
    let (server, person, agent) = setup().await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    for state in ["failed", "canceled"] {
        let task = create(&server, &agent, SPACE, "Final work").await;
        let key = task["key"].as_str().unwrap();
        let changes = json!({"state":state, "state_reason":"Stopped."});
        change(&server, &agent, &task, changes).await;
        let ended = read(&server, &person, key).await;
        assert_ended_write_refusals(
            &server,
            (&person, &agent, &bob_agent),
            (&task, &ended),
            state,
        )
        .await;
    }
    server.stop().await;
}

async fn assert_ended_write_refusals(
    server: &Server,
    (person, agent, bob_agent): (&Value, &Value, &Value),
    (task, ended): (&Value, &Value),
    state: &str,
) {
    let key = task["key"].as_str().unwrap();
    let at = DateTime::parse_from_rfc3339(ended["ended_at"].as_str().unwrap())
        .unwrap()
        .format("%b %-d, %-I:%M %p UTC");
    let expected = |who: &str| {
        if state == "failed" {
            format!(
                "{key} failed at {at}: Stopped. Retry it by starting a new task linked to {key}."
            )
        } else {
            format!(
                "{key} was canceled by {who} at {at}: alice's Research agent won't do this. Record follow-up work by starting a new task."
            )
        }
    };
    let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
    let cases = [
        (agent, Method::POST, "/claim", Value::Null, "Research agent"),
        (
            agent,
            Method::POST,
            "/checkpoints",
            json!({"headline":"Late"}),
            "Research agent",
        ),
        (
            agent,
            Method::PATCH,
            "",
            json!({"title":"Late"}),
            "Research agent",
        ),
        (
            agent,
            Method::POST,
            "/finish",
            json!({"state":"done"}),
            "Research agent",
        ),
        (
            bob_agent,
            Method::POST,
            "/checkpoints",
            json!({"headline":"Late"}),
            "alice's Research agent",
        ),
    ];
    for (tokens, method, suffix, body, who) in cases {
        let response = request(server, tokens, method, &format!("{path}{suffix}"), body).await;
        let code = format!("task.{state}");
        let refusal = assert_problem(response, StatusCode::CONFLICT, &code).await;
        assert_eq!(refusal["detail"], expected(who));
    }
    assert_eq!(read(server, person, key).await, *ended);
    assert_eq!(outline(server, person, key).await, json!([]));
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
            json!({"result":{"headline":"Forbidden"}}),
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
async fn cancel_abandoned_task_requires_admin_confirmation() {
    let (server, person, agent) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "admin").await;
    let task = create(&server, &agent, SPACE, "Abandoned task").await;
    super::helpers::abandon(&server, &task).await;
    let path = format!(
        "{}/{}/cancel",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    );
    let cancel = |body| request(&server, &bob, Method::POST, &path, body);

    let preview = assert_problem(
        cancel(json!({"reason":"Stopped"})).await,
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
    let key = task["key"].as_str().unwrap();
    assert_eq!(read(&server, &person, key).await["state"], "working");

    let write_key = Uuid::now_v7().to_string();
    let confirmed = json!({"reason":"Stopped","confirm":true});
    let cancel_confirmed =
        |body| idempotency::send(&server, &bob, (Method::POST, &path, &write_key), body);
    let response = cancel_confirmed(confirmed.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let canceled: Value = response.json().await.unwrap();
    assert_eq!(canceled["state"], "canceled");
    assert_eq!(read(&server, &person, key).await["state"], "canceled");

    space_member(&server, &person, Method::PATCH, "contributor").await;
    assert_problem(
        cancel_confirmed(confirmed).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn change_task_fails_when_person_became_viewer() {
    let (server, person, _) = setup().await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Bob task").await;
    change(
        &server,
        &agent,
        &task,
        json!({"result":{"headline":"Existing result"}}),
    )
    .await;
    space_member(&server, &person, Method::PATCH, "viewer").await;
    for tokens in [&bob, &agent] {
        for changes in [
            json!({"title":"Forbidden"}),
            json!({"state":"done"}),
            json!({"result":{"next":"Forbidden"}}),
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
        (json!({"result":{}}), "result", "required"),
        (
            json!({"result":{"next":"x".repeat(20_001)}}),
            "result.next",
            "too_long",
        ),
        (
            json!({"title":"Uncommitted","result":{"next":"\u{4e2d}".repeat(20_001)}}),
            "result.next",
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
    assert_patch_malformed(&server, &person, &agent, &task, &original).await;
    assert_cancel_malformed(&server, &person, &agent, &task, &original).await;
    assert_agent_cancel_invalid(&server, &person, &agent, &task, &original).await;
    assert_person_cancel_validation(&server, &person, &task, &original).await;
    assert_task_text_limits(&server, &agent, &task).await;
    server.stop().await;
}

async fn assert_patch_malformed(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let id = task["task_id"].as_str().unwrap_or_default();
    for body in [
        json!({"title":null}),
        json!({"result":null}),
        json!({"result_version":1}),
    ] {
        assert_problem(
            change_request(server, agent, SPACE, id, body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
}

async fn assert_cancel_malformed(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let cancel_path = format!(
        "{}/{}/cancel",
        tasks_path(),
        task["task_id"].as_str().unwrap_or_default()
    );
    for (caller, body) in [
        (agent, json!({"reason":null})),
        (person, json!({"reason":null})),
        (agent, json!({"side_effects":null})),
        (
            agent,
            json!({"reason":{"code":"stopped","words":"Stopped","extra":1}}),
        ),
        (agent, json!({"reason":{"code":null,"words":"Stopped"}})),
        (agent, json!({"reason":{"code":"stopped","words":null}})),
        (
            agent,
            json!({"reason":{"code":"stopped","words":"Stopped","of":null}}),
        ),
    ] {
        assert_problem(
            request(server, caller, Method::POST, &cancel_path, body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
}

async fn assert_agent_cancel_invalid(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let cancel_path = format!(
        "{}/{}/cancel",
        tasks_path(),
        task["task_id"].as_str().unwrap_or_default()
    );
    for (body, field, code) in [
        (json!({}), "reason", "required"),
        (json!({"reason":123}), "reason", "invalid"),
        (json!({"reason":"Stopped"}), "reason", "invalid"),
        (
            json!({"reason":{"words":"Stopped"}}),
            "reason.code",
            "required",
        ),
        (
            json!({"reason":{"code":"bogus","words":"Stopped"}}),
            "reason.code",
            "invalid",
        ),
        (
            json!({"reason":{"code":"stopped"}}),
            "reason.words",
            "required",
        ),
        (
            json!({"reason":{"code":"duplicate","words":"Dup"}}),
            "reason.of",
            "required",
        ),
    ] {
        let error = assert_problem(
            request(server, agent, Method::POST, &cancel_path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["code"], code);
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
    assert_non_duplicate_of_rejected(server, person, agent, &cancel_path, original).await;
}

async fn assert_non_duplicate_of_rejected(
    server: &Server,
    person: &Value,
    agent: &Value,
    cancel_path: &str,
    original: &Value,
) {
    for of in [json!("T-1"), json!(""), json!("  "), json!(123)] {
        let body = json!({"reason":{"code":"stopped","words":"Stopped","of":of}});
        let error = assert_problem(
            request(server, agent, Method::POST, cancel_path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], "reason.of");
        assert_eq!(error["errors"][0]["code"], "invalid");
        assert_eq!(
            error["errors"][0]["detail"],
            "Send reason.of only when code is duplicate."
        );
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
}

async fn assert_person_cancel_validation(
    server: &Server,
    person: &Value,
    task: &Value,
    original: &Value,
) {
    let cancel_path = format!(
        "{}/{}/cancel",
        tasks_path(),
        task["task_id"].as_str().unwrap_or_default()
    );
    for (body, field, code) in [
        (json!({}), "reason", "required"),
        (json!({"reason":123}), "reason", "invalid"),
        (
            json!({"reason":"Stopped","side_effects":"Left branch"}),
            "side_effects",
            "invalid",
        ),
    ] {
        let error = assert_problem(
            request(server, person, Method::POST, &cancel_path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["code"], code);
        assert_eq!(&read(server, person, &task_key(1)).await, original);
    }
}

async fn change_request(
    server: &Server,
    tokens: &Value,
    space: &str,
    id: &str,
    changes: Value,
) -> Response {
    let path = format!("{}/tasks/{id}", namespace_space_path(space));
    let is_agent =
        decode_claims(tokens["access_token"].as_str().unwrap())["kind"] == "agent_sign_in";
    let (method, path, body) = match changes["state"].as_str() {
        Some("done" | "failed") => (Method::POST, format!("{path}/finish"), finish(changes)),
        Some("canceled") => {
            let reason = if let Some(reason) = changes.get("reason") {
                reason.clone()
            } else if is_agent {
                json!({"code":"wont_do","words":changes["state_reason"]})
            } else {
                changes["state_reason"].clone()
            };
            (
                Method::POST,
                format!("{path}/cancel"),
                json!({"reason":reason, "confirm":changes["confirm"].as_bool().unwrap_or(false)}),
            )
        }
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
    let object = stored.as_object_mut().unwrap();
    object.remove("removed");
    object.remove("say");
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
            let detail = refused["detail"].as_str().unwrap();
            assert!(detail.contains("was removed from the space."), "{detail}");
            assert!(!detail.contains("Team"), "{detail}");
        } else {
            assert_eq!(refused, missing);
        }
    }
}

async fn assert_task_text_limits(server: &Server, agent: &Value, task: &Value) {
    let title = "\u{4e2d}".repeat(200);
    let headline = "\u{4e2d}".repeat(200);
    let next = "\u{4e2d}".repeat(20_000);
    change(
        server,
        agent,
        task,
        json!({"title":title,"result":{"headline":headline,"next":next}}),
    )
    .await;
    let changed = change(server, agent, task, json!({"state":"done"})).await;
    assert_eq!(changed["title"], title);
    assert_eq!(
        changed["result"],
        json!({
            "headline":headline,
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":next,
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    assert_eq!(changed["state"], "done");
    assert!(millis(&changed["ended_at"]).as_i64().unwrap() > 0);
    for body in [
        json!({"result":{"headline":"After done"}}),
        json!({"result":{"next":"After done"}}),
    ] {
        assert_problem(
            change_request(
                server,
                agent,
                SPACE,
                task["task_id"].as_str().unwrap(),
                body,
            )
            .await,
            StatusCode::CONFLICT,
            "task.state_invalid",
        )
        .await;
    }
}

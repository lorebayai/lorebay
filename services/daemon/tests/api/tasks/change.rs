use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::idempotency;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use api_helpers::{
    Server, TEST_PASSWORD, assert_problem, authorize_for, call, create_space, decode_claims, login,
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
    assert_eq!(read(&server, &person, &task_key(1)).await, done);
    assert_eq!(read(&server, &person, &task_key(2)).await, failed);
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
    assert_eq!(read(&server, &person, &task_key(1)).await, ended);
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
        if state == "canceled" {
            json!({"state":state, "reason":{"code":"stopped","words":"Stopped"}})
        } else {
            json!({"state":state, "state_reason":"Stopped"})
        },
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
            json!({"result":{"headline":"Forbidden change"}}),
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
    assert_waiting_abandoned_flag(&server, &person, &bob, &agent).await;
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

#[expect(
    clippy::too_many_lines,
    reason = "one API scenario exercises waiting agent_silent appearance, list exclusion, clearing, and cancel"
)]
async fn assert_waiting_abandoned_flag(
    server: &Server,
    person: &Value,
    bob: &Value,
    agent: &Value,
) {
    let waiting_task = create(server, agent, SPACE, "Waiting abandoned").await;
    let caller_person_id =
        call(server, agent, "list_spaces", json!({})).await["items"][0]["caller_person_id"].clone();
    call(
        server,
        agent,
        "ask_question",
        json!({
            "space_id": server.space_id(),
            "task_id": waiting_task["task_id"],
            "to": caller_person_id,
            "question": "Need input?",
            "wait": true
        }),
    )
    .await;
    let key = waiting_task["key"].as_str().unwrap();
    let fresh = read(server, person, key).await;
    assert_eq!(fresh["state"], "waiting");
    assert_eq!(fresh["flags"], json!([]));
    let cancel_path = format!(
        "{}/{}/cancel",
        tasks_path(),
        waiting_task["task_id"].as_str().unwrap()
    );
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &cancel_path,
            json!({"reason": "Stopped", "confirm": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.not_abandoned",
    )
    .await;

    super::helpers::abandon(server, &waiting_task).await;
    let silent = read(server, person, key).await;
    assert_eq!(
        silent["flags"],
        json!([{"kind": "agent_silent", "words": "agent silent for 1 d"}])
    );
    let space_tasks = api_helpers::list(server, person, &tasks_path()).await;
    let space_item = space_tasks
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["task_id"] == waiting_task["task_id"])
        .unwrap();
    assert_eq!(space_item["flags"], json!([]));
    let ns_tasks = api_helpers::list(server, person, &api_helpers::namespace_path("/tasks")).await;
    let ns_item = ns_tasks
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["task_id"] == waiting_task["task_id"])
        .unwrap();
    assert_eq!(ns_item["flags"], json!([]));

    let _ = read(server, agent, key).await;
    assert_eq!(read(server, person, key).await["flags"], json!([]));
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &cancel_path,
            json!({"reason": "Stopped", "confirm": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "task.not_abandoned",
    )
    .await;

    super::helpers::abandon(server, &waiting_task).await;
    assert_problem(
        request(
            server,
            bob,
            Method::POST,
            &cancel_path,
            json!({"reason": "Stopped"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let canceled = request(
        server,
        bob,
        Method::POST,
        &cancel_path,
        json!({"reason": "Stopped", "confirm": true}),
    )
    .await;
    assert_eq!(canceled.status(), StatusCode::OK);
    let canceled = canceled.json::<Value>().await.unwrap();
    assert_eq!(canceled["state"], "canceled");
    assert_eq!(canceled["flags"], json!([]));
    assert_eq!(read(server, person, key).await["flags"], json!([]));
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
            assert!(refused["detail"].as_str().unwrap().contains("Team"));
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

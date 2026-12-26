use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, call, call_error, create_space, list_page, login, namespace_space_path,
    request,
};
use crate::space_members::helpers::set_goal;

use super::helpers::{SPACE, create, plan, read, setup, setup_on, space_member, tasks_path};

async fn patch_goal(
    server: &Server,
    tokens: &Value,
    space: &str,
    task: &str,
    goal: &str,
) -> reqwest::Response {
    let path = format!("{}/tasks/{task}", namespace_space_path(space));
    request(
        server,
        tokens,
        Method::PATCH,
        &path,
        json!({ "goal": goal }),
    )
    .await
}

async fn drop_goal(server: &Server, person: &Value, key: &str, reason: &str) {
    let path = format!("{}/goals/{key}/drop", namespace_space_path(SPACE));
    let response = request(
        server,
        person,
        Method::POST,
        &path,
        json!({ "reason": reason, "confirm": true }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn holder_files_and_unfiles_working_task_over_mcp() {
    let (server, person, agent) = setup().await;
    let goal = set_goal(&server, &person, "Launch docs").await;
    let task = create(&server, &agent, SPACE, "Draft guide").await;
    let task_id = task["task_id"].as_str().unwrap();
    let goal_id = goal["id"].as_str().unwrap();

    let filed = call(
        &server,
        &agent,
        "change_task",
        json!({ "task_id": task_id, "goal_id": goal_id }),
    )
    .await;
    assert_eq!(filed["goal"]["id"], goal_id);
    assert_eq!(filed["goal"]["key"], goal["key"]);

    let fetched = read(&server, &person, task["key"].as_str().unwrap()).await;
    assert_eq!(fetched["goal"]["id"], goal_id);

    let list_url = format!("{}?goal={goal_id}", tasks_path());
    let listed = list_page(&server, &person, &list_url, &[]).await;
    assert_eq!(listed["items"][0]["task_id"], task_id);

    let goal_path = format!("{}/goals/{goal_id}", namespace_space_path(SPACE));
    let read_goal: Value = request(&server, &person, Method::GET, &goal_path, json!(null))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(read_goal["work"]["counts"]["working"], 1);

    let unfiled = call(
        &server,
        &agent,
        "change_task",
        json!({ "task_id": task_id, "goal_id": "unfiled" }),
    )
    .await;
    assert_eq!(unfiled["goal"], Value::Null);
    server.stop().await;
}

#[tokio::test]
async fn task_person_moves_done_task_on_web_api() {
    let (server, person, agent) = setup().await;
    let first = set_goal(&server, &person, "First goal").await;
    let second = set_goal(&server, &person, "Second goal").await;
    let created = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Close sprint", "goal": first["key"] }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let task: Value = created.json().await.unwrap();
    let task_id = task["task_id"].as_str().unwrap();

    let finished = request(
        &server,
        &agent,
        Method::POST,
        &format!("{}/{task_id}/finish", tasks_path()),
        json!({ "state": "done", "result": { "headline": "Wrapped" } }),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);

    let moved = patch_goal(
        &server,
        &person,
        SPACE,
        task_id,
        second["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    let body: Value = moved.json().await.unwrap();
    assert_eq!(body["goal"]["id"], second["id"]);
    server.stop().await;
}

#[tokio::test]
async fn unrelated_contributor_cannot_file_task() {
    let (server, owner, agent) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let goal = set_goal(&server, &owner, "Launch docs").await;
    let task = create(&server, &agent, SPACE, "Draft guide").await;
    let task_id = task["task_id"].as_str().unwrap();

    assert_problem(
        patch_goal(&server, &bob, SPACE, task_id, goal["key"].as_str().unwrap()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        read(&server, &owner, task["key"].as_str().unwrap()).await["goal"],
        Value::Null
    );
    server.stop().await;
}

#[tokio::test]
async fn inactive_target_goal_refused_with_change_message() {
    let (server, person, agent) = setup().await;
    let goal = set_goal(&server, &person, "Old goal").await;
    drop_goal(
        &server,
        &person,
        goal["key"].as_str().unwrap(),
        "No longer needed",
    )
    .await;
    let task = create(&server, &agent, SPACE, "Draft guide").await;
    let task_id = task["task_id"].as_str().unwrap();

    let problem = assert_problem(
        patch_goal(
            &server,
            &person,
            SPACE,
            task_id,
            goal["key"].as_str().unwrap(),
        )
        .await,
        StatusCode::CONFLICT,
        "task.goal_not_in_force",
    )
    .await;
    let detail = problem["detail"].as_str().unwrap();
    assert!(detail.starts_with("Nothing changed."), "{detail}");
    assert!(detail.contains("No longer needed"), "{detail}");
    assert_eq!(
        read(&server, &person, task["key"].as_str().unwrap()).await["goal"],
        Value::Null
    );
    server.stop().await;
}

#[tokio::test]
async fn agent_cannot_unfile_task_under_inactive_goal() {
    let (server, person, agent) = setup().await;
    let goal = set_goal(&server, &person, "Old goal").await;
    let created = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Draft guide", "goal": goal["key"] }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let task: Value = created.json().await.unwrap();
    let task_id = task["task_id"].as_str().unwrap();
    drop_goal(&server, &person, goal["key"].as_str().unwrap(), "Closed").await;

    let error = call_error(
        &server,
        &agent,
        "change_task",
        json!({ "task_id": task_id, "goal_id": "unfiled" }),
    )
    .await;
    assert_eq!(error["code"], "task.state_invalid");
    assert_eq!(
        read(&server, &person, task["key"].as_str().unwrap()).await["goal"]["id"],
        goal["id"]
    );
    server.stop().await;
}

#[tokio::test]
async fn other_space_goal_is_refused_with_not_found() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Other").await;
    let other_goal_resp = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/goals", namespace_space_path("other")),
        json!({
            "title": "Other goal",
            "outcome": "Ships elsewhere",
            "checks": [{ "wording": "Done" }],
            "due": "2099-12-31"
        }),
    )
    .await;
    assert_eq!(other_goal_resp.status(), StatusCode::CREATED);
    let other_goal: Value = other_goal_resp.json().await.unwrap();
    let task = create(&server, &agent, SPACE, "Draft guide").await;

    let problem = assert_problem(
        patch_goal(
            &server,
            &person,
            SPACE,
            task["task_id"].as_str().unwrap(),
            other_goal["id"].as_str().unwrap(),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "goal");
    assert_eq!(
        read(&server, &person, task["key"].as_str().unwrap()).await["goal"],
        Value::Null
    );
    server.stop().await;
}

#[tokio::test]
async fn start_without_goal_offers_active_goals_with_cap() {
    let configured = Server::configured(|config| {
        config["tasks"]["advanced"] = json!({ "start_goals_offered": 1 });
    })
    .await;
    let (server, person, agent) = setup_on(configured).await;
    let first = set_goal(&server, &person, "Active one").await;
    let second = set_goal(&server, &person, "Active two").await;
    let dropped = set_goal(&server, &person, "Dropped one").await;
    drop_goal(&server, &person, dropped["key"].as_str().unwrap(), "Done").await;

    let started = create(&server, &agent, SPACE, "Unfiled job").await;
    let offered = started["goals_to_file_under"].as_array().unwrap();
    assert_eq!(offered.len(), 1);
    let id = offered[0]["id"].as_str().unwrap();
    assert!(id == first["id"] || id == second["id"], "{offered:?}");
    assert_eq!(started["more_goals"], true);

    let filed = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Filed job", "goal": first["key"] }),
    )
    .await;
    assert_eq!(filed.status(), StatusCode::CREATED);
    let filed_body: Value = filed.json().await.unwrap();
    assert!(filed_body.get("goals_to_file_under").is_none());
    assert!(filed_body.get("more_goals").is_none());
    server.stop().await;
}

#[tokio::test]
async fn start_without_goal_in_empty_space_omits_goal_offers() {
    let (server, _person, agent) = setup().await;
    let started = create(&server, &agent, SPACE, "Standalone").await;
    assert!(started.get("goals_to_file_under").is_none());
    assert!(started.get("more_goals").is_none());
    server.stop().await;
}

async fn setup_plan_pair(server: &Server, agent: &Value, goal_key: &str) -> (Value, Value) {
    let goals = format!("{}/goals", namespace_space_path(SPACE));
    assert_eq!(
        request(
            server,
            agent,
            Method::POST,
            &format!("{goals}/{goal_key}/pursue"),
            json!(null),
        )
        .await
        .status(),
        StatusCode::OK
    );
    let rev1 = request(
        server,
        agent,
        Method::POST,
        &format!("{goals}/{goal_key}/plan/revisions"),
        json!({
            "base": 0,
            "reason": "First plan",
            "items": [
                { "title": "Keep me", "brief": "Work item." },
                { "title": "Move me", "brief": "Moves away." }
            ]
        }),
    )
    .await;
    assert_eq!(rev1.status(), StatusCode::CREATED);
    let body: Value = rev1.json().await.unwrap();
    (
        body["plan"]["items"][0].clone(),
        body["plan"]["items"][1].clone(),
    )
}

#[tokio::test]
async fn plan_revision_leaves_moved_task_alone() {
    let (server, person, agent) = setup().await;
    let g1 = set_goal(&server, &person, "Goal one").await;
    let g2 = set_goal(&server, &person, "Goal two").await;
    let g1_key = g1["key"].as_str().unwrap();
    let (keep, moved) = setup_plan_pair(&server, &agent, g1_key).await;
    let moved_id = moved["task_id"].as_str().unwrap();

    let claimed = request(
        &server,
        &agent,
        Method::POST,
        &format!("{}/{moved_id}/claim", tasks_path()),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status(), StatusCode::OK);
    let moved_resp = patch_goal(
        &server,
        &agent,
        SPACE,
        moved_id,
        g2["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(moved_resp.status(), StatusCode::OK);

    let goals = format!("{}/goals", namespace_space_path(SPACE));
    let rev2 = request(
        &server,
        &agent,
        Method::POST,
        &format!("{goals}/{g1_key}/plan/revisions"),
        json!({
            "base": 1,
            "reason": "Drop moved",
            "items": [{ "task": keep["task_id"] }]
        }),
    )
    .await;
    let status = rev2.status();
    let rev2_body: Value = rev2.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{rev2_body}");
    assert!(
        !rev2_body["flagged"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .any(|item| item["task_id"] == moved["task_id"]),
        "{rev2_body}"
    );
    let after = read(&server, &person, moved["key"].as_str().unwrap()).await;
    assert_eq!(after["state"], "working");
    assert_eq!(after["goal"]["id"], g2["id"]);
    server.stop().await;
}

#[tokio::test]
async fn goal_notice_keeps_originating_goal_after_move() {
    let (server, person, agent) = setup().await;
    let first = set_goal(&server, &person, "Original goal").await;
    let second = set_goal(&server, &person, "New goal").await;
    let created = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Notice check", "goal": first["key"] }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let task: Value = created.json().await.unwrap();
    let task_id = task["task_id"].as_str().unwrap();

    drop_goal(&server, &person, first["key"].as_str().unwrap(), "Stopped").await;
    let moved = patch_goal(
        &server,
        &person,
        SPACE,
        task_id,
        second["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);

    let arrivals = call(&server, &agent, "list_arrivals", json!({})).await;
    let notice = arrivals["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "goal_dropped")
        .unwrap();
    assert_eq!(notice["key"], first["key"]);
    server.stop().await;
}

#[tokio::test]
async fn drop_goal_cancels_planned_child_in_other_goal() {
    let (server, person, agent) = setup().await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let members = list_page(
        &server,
        &person,
        &format!("{}/members", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    let bob_id = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["person"]["username"] == "bob")
        .unwrap()["person"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = set_goal(&server, &person, "Parent goal").await;
    let second = set_goal(&server, &person, "Child goal").await;
    let parent_resp = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Parent task", "goal": first["key"] }),
    )
    .await;
    assert_eq!(parent_resp.status(), StatusCode::CREATED);
    let parent: Value = parent_resp.json().await.unwrap();
    let child = plan(&server, &agent, &parent, "Child task").await;

    let moved_parent = patch_goal(
        &server,
        &agent,
        SPACE,
        parent["task_id"].as_str().unwrap(),
        second["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(moved_parent.status(), StatusCode::OK);
    let offer = request(
        &server,
        &agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/offer",
            namespace_space_path(SPACE),
            parent["task_id"].as_str().unwrap()
        ),
        json!({ "to": bob_id, "note": "Can you take this?" }),
    )
    .await;
    let offer_status = offer.status();
    let offer_text = offer.text().await.unwrap();
    assert_eq!(offer_status, StatusCode::CREATED, "{offer_text}");
    drop_goal(&server, &person, second["key"].as_str().unwrap(), "Done").await;

    let child_after = read(&server, &person, child["key"].as_str().unwrap()).await;
    assert_eq!(child_after["state"], "canceled");
    server.stop().await;
}

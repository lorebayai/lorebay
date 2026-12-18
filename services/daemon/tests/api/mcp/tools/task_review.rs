use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{Server, authorize_for, call, call_error, login, task_key};
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn claim_task_names_other_party_and_explains_final_states() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Other worker").await;
    let task = tasks::create(&server, &agent, SPACE, "Held work").await;
    let error = refused_claim(&server, &other, &task).await;
    assert_eq!(error["code"], "task.held");
    let message = error["detail"].as_str().unwrap();
    assert!(message.contains("Research agent since"));
    assert!(!message.contains("take over"));
    let done_task = tasks::create(&server, &agent, SPACE, "Done work").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":done_task["task_id"],"state":"done","result":{"headline":"Done"}}),
    )
    .await;
    for (caller, expected_hint) in [(&agent, "create a new task"), (&other, "create a new task")] {
        let error = refused_claim(&server, caller, &done_task).await;
        assert_eq!(error["code"], "task.state_invalid");
        assert_eq!(
            error["detail"],
            format!("Operation is not allowed while the task is done; {expected_hint}")
        );
        assert_eq!(
            tasks::read(&server, &person, done_task["key"].as_str().unwrap()).await["state"],
            "done"
        );
    }
    for state in ["failed", "canceled"] {
        assert_claim_refuses_final_task(&server, &person, &agent, state).await;
    }
    server.stop().await;
}

async fn assert_claim_refuses_final_task(
    server: &Server,
    person: &Value,
    agent: &Value,
    state: &str,
) {
    let task = tasks::create(server, agent, SPACE, "Final work").await;
    if state == "canceled" {
        call(
            server,
            agent,
            "cancel_task",
            json!({"task_id":task["task_id"],"reason":{"code":"wont_do","words":"Stopped"}}),
        )
        .await;
    } else {
        call(
            server,
            agent,
            "finish_task",
            json!({"task_id":task["task_id"],"state":"failed","reason":"Stopped"}),
        )
        .await;
    }
    let error = refused_claim(server, agent, &task).await;
    assert_eq!(error["code"], "task.state_invalid");
    let message = error["detail"].as_str().unwrap();
    assert!(message.contains(state));
    assert!(message.contains("create a new task"));
    assert!(!message.contains("reopen"));
    assert_eq!(
        tasks::read(server, person, task["key"].as_str().unwrap()).await["state"],
        state
    );
}

#[tokio::test]
async fn draft_and_finish_tools_refuse_planned_state_by_schema() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Started work").await;
    for tool in ["change_task", "finish_task"] {
        let before_work = call_error(
            &server,
            &agent,
            tool,
            json!({"task_id":task["task_id"], "state":"planned"}),
        )
        .await;
        assert_eq!(before_work["code"], "validation.failed");
        assert_eq!(before_work["errors"][0]["field"], "state");
    }
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["state"],
        "working"
    );
    call(
        &server,
        &agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"], "headline":"Recorded work"}),
    )
    .await;
    let after_checkpoint = tasks::read(&server, &person, &task_key(1)).await;
    for tool in ["change_task", "finish_task"] {
        let after_work = call_error(
            &server,
            &agent,
            tool,
            json!({"task_id":task["task_id"], "state":"planned"}),
        )
        .await;
        assert_eq!(after_work["code"], "validation.failed");
        assert_eq!(after_work["errors"][0]["field"], "state");
    }
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await,
        after_checkpoint
    );
    let ended = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"], "state":"done", "result":{"headline":"Done"}}),
    )
    .await;
    assert_eq!(ended["state"], "done");
    let final_edit = call_error(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"], "title":"After done"}),
    )
    .await;
    assert_eq!(final_edit["code"], "task.state_invalid");
    server.stop().await;
}

#[tokio::test]
async fn planned_task_keeps_planner_after_cross_party_claim() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Other worker").await;
    let parent = tasks::create(&server, &agent, SPACE, "Planning work").await;
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Planned work","parent":parent["task_id"]}),
    )
    .await;
    let claimed = hold(&server, &other, &task, "claim_task").await;
    assert_eq!(claimed["person"], "bob");
    assert_eq!(claimed["planner"], "alice");
    assert_eq!(claimed["planner_agent_name"], "Research agent");
    server.stop().await;
}

async fn refused_claim(server: &Server, agent: &Value, task: &Value) -> Value {
    call_error(
        server,
        agent,
        "claim_task",
        json!({"task_id":task["task_id"]}),
    )
    .await
}

async fn hold(server: &Server, agent: &Value, task: &Value, tool: &str) -> Value {
    call(server, agent, tool, json!({"task_id":task["task_id"]})).await
}

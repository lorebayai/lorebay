use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{NEWEST_VERSION, Server, authorize_for, call, call_error, invoke, login};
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
        let task = tasks::create(&server, &agent, SPACE, "Final work").await;
        let (tool, mut arguments) = if state == "canceled" {
            (
                "cancel_task",
                json!({"reason":{"code":"wont_do","words":"Stopped"}}),
            )
        } else {
            ("finish_task", json!({"state":"failed","reason":"Stopped"}))
        };
        arguments["task_id"] = task["task_id"].clone();
        call(&server, &agent, tool, arguments).await;
        let error = refused_claim(&server, &agent, &task).await;
        assert_eq!(error["code"], format!("task.{state}"));
        let message = error["detail"].as_str().unwrap();
        assert!(message.contains(state));
        assert!(message.contains("starting a new task"));
        assert!(!message.contains("reopen"));
        assert_eq!(
            tasks::read(&server, &person, task["key"].as_str().unwrap()).await["state"],
            state
        );
    }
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
    let claimed = invoke(
        &server,
        &other,
        "claim_task",
        json!({"task_id":task["task_id"]}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(claimed["isError"], false, "{claimed}");
    assert!(
        claimed["content"].as_array().unwrap().iter().any(|block| {
            let text = block["text"].as_str().unwrap_or("");
            text.contains("upload_file") && text.contains("repository")
        }),
        "{claimed}"
    );
    let claimed = &claimed["structuredContent"];
    assert_eq!(claimed["person"], "bob");
    assert_eq!(claimed["planner"], "alice");
    assert_eq!(claimed["planner_agent_name"], "alice's Research agent");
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

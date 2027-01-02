use lorebay_http::ApiTime;

use serde_json::{Value, json};

use crate::helpers::{
    NEWEST_VERSION, Server, call_error, call_version, initialize, invoke, without_marks,
};
use crate::tasks::helpers::{self as tasks};

#[tokio::test]
async fn call_change_and_finish_task_return_task_title_and_set_status() {
    let (server, person, agent) = tasks::setup().await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &agent, version).await;
        }
        let task = call_version(
            &server,
            &agent,
            "start_task",
            json!({"space_id":server.space_id(), "title":version}),
            version,
        )
        .await;
        let renamed = call_version(
            &server,
            &agent,
            "change_task",
            json!({"task_id":task["task_id"], "title":"Revised title"}),
            version,
        )
        .await;
        assert_eq!(
            (&renamed["task_title"], &renamed["state"]),
            (&json!("Revised title"), &json!("working"))
        );
        let updated = call_version(
            &server,
            &agent,
            "finish_task",
            json!({"task_id":task["task_id"], "state":"done", "result":{"headline":"First result", "next":"First result"}}),
            version,
        )
        .await;
        assert_eq!(
            (
                &updated["task_title"],
                &updated["state"],
                &updated["result_version"],
                &updated["agent_name"]
            ),
            (
                &json!("Revised title"),
                &json!("done"),
                &json!(1),
                &json!("Research agent")
            )
        );
        assert_eq!(
            updated["result"],
            json!({"headline":"First result","deliverables":[],"decisions":[],"verified":[],"open":[],"next":"First result","confidence":null,"empty_sections":["deliverables","decisions","verified","open","confidence"]})
        );
        assert!(serde_json::from_value::<ApiTime>(updated["started_at"].clone()).is_ok());
        assert!(serde_json::from_value::<ApiTime>(updated["ended_at"].clone()).is_ok());
        assert!(updated["ended_at"].as_str().unwrap() >= updated["started_at"].as_str().unwrap());
        assert_readback(&server, &person, &updated).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn call_add_checkpoint_and_reopen_fail_when_task_is_done() {
    let (server, person, agent) = tasks::setup().await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &agent, version).await;
        }
        let task = call_version(
            &server,
            &agent,
            "start_task",
            json!({"space_id":server.space_id(), "title":version}),
            version,
        )
        .await;
        let updated = call_version(&server, &agent, "finish_task", json!({"task_id":task["task_id"], "state":"done", "result":{"headline":"First result", "next":"First result"}}), version).await;
        let error = call_error(
            &server,
            &agent,
            "add_checkpoint",
            json!({"task_id":task["task_id"], "headline":"Refused"}),
        )
        .await;
        assert_eq!(
            (&error["code"], &error["detail"]),
            (
                &json!("task.state_invalid"),
                &json!("Operation is not allowed while the task is done; create a new task")
            )
        );
        let response = invoke(
            &server,
            &agent,
            "finish_task",
            json!({"task_id":task["task_id"],"state":"failed","reason":"Reopen attempt"}),
            version,
        )
        .await;
        assert_eq!(
            (&response["isError"], &response["structuredContent"]["code"]),
            (&json!(true), &json!("task.state_invalid"))
        );
        assert!(
            response["structuredContent"]["detail"]
                .as_str()
                .unwrap()
                .contains("create a new task")
        );
        assert_readback(&server, &person, &updated).await;
        refuse_result_after_done(&server, &person, &agent, &updated, version).await;
    }
    server.stop().await;
}

async fn refuse_result_after_done(
    server: &Server,
    person: &Value,
    agent: &Value,
    updated: &Value,
    version: &str,
) {
    let response = invoke(
        server,
        agent,
        "change_task",
        json!({"task_id":updated["task_id"], "result":{"headline":"Replacement result"}}),
        version,
    )
    .await;
    assert_eq!(response["isError"], true, "{response}");
    assert_eq!(response["structuredContent"]["code"], "task.state_invalid");
    assert_readback(server, person, updated).await;
}

async fn assert_readback(server: &Server, person: &Value, updated: &Value) {
    assert_eq!(updated["task_title"], updated["title"]);
    let mut expected = updated.clone();
    let object = expected.as_object_mut().unwrap();
    object.remove("task_title");
    object.remove("say");
    assert_eq!(object.remove("outcome"), Some(json!("done")));
    assert_eq!(
        without_marks(tasks::without_reader_hints(
            tasks::read(server, person, updated["key"].as_str().unwrap()).await
        )),
        expected
    );
}

#[tokio::test]
async fn task_tools_tell_agent_to_replace_task_key_with_id() {
    let (server, _, agent) = tasks::setup().await;
    for (tool, input) in [
        ("get_task", json!({"task_id":"T-1"})),
        ("finish_task", json!({"task_id":"T-1", "state":"done"})),
        ("accept_task", json!({"task_id":"T-1", "version":1})),
    ] {
        let refusal = call_error(&server, &agent, tool, input).await;
        assert_eq!(refusal["errors"][0]["field"], "task_id");
        let detail = refusal["errors"][0]["detail"].as_str().unwrap();
        assert!(
            detail.contains("task_id") && detail.contains("list_tasks"),
            "{detail}"
        );
    }
    server.stop().await;
}

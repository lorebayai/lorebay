use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    NEWEST_VERSION, Server, authorize_for, call, invoke, list_page, named_agent_id, namespace_path,
    namespace_space_path, request,
};
use crate::tasks::helpers::{self as tasks, SPACE};

const HEADING: &str = "Others' work in ";

/// Another agent's task in the team's space, with one checkpoint.
async fn others_task(server: &Server, person: &Value) -> Value {
    let writer = authorize_for(server, person, "Writer").await;
    let arguments = json!({"space_id": server.space_id(), "title": "Book the van"});
    let started = call(server, &writer, "start_task", arguments).await;
    let checkpoint = json!({"task_id": started["task_id"], "headline": "Van booked"});
    call(server, &writer, "add_checkpoint", checkpoint).await;
    started["task_id"].clone()
}

async fn get(server: &Server, tokens: &Value, path: &str) -> Value {
    let path = namespace_path(path);
    let response = request(server, tokens, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

/// A start tells of the task in its member and once in its text, with no block of its own.
fn assert_told_once(result: &Value, task: &Value) {
    let start = &result["structuredContent"];
    assert_eq!(start["news"]["items"][0]["task_id"], *task, "{result}");
    let text = start["text"].as_str().unwrap();
    assert_eq!(text.matches(HEADING).count(), 1, "{result}");
    let blocks = result["content"].as_array().unwrap();
    let own = |block: &Value| block["text"].as_str().unwrap().starts_with(HEADING);
    assert!(!blocks.iter().any(own), "{result}");
}

#[tokio::test]
async fn session_start_tells_others_work_once_on_each_channel() {
    let (server, person, reader) = tasks::setup().await;
    let task = others_task(&server, &person).await;
    let joiner = server.register_client("Harbor").await;
    let code = server.approve_code(&joiner).await;
    let joiner: Value = server
        .exchange_code(&joiner, &code)
        .await
        .json()
        .await
        .unwrap();
    let prompt = format!("{}/join-prompt?tool=other", namespace_space_path(SPACE));
    let prompt = list_page(&server, &person, &prompt, &[]).await;

    let route = get(&server, &reader, "/session-start?space=team&news=true").await;
    let arguments = json!({"space_id": server.space_id()});
    let name = "get_session_start";
    let fetched = invoke(&server, &reader, name, arguments, NEWEST_VERSION).await;
    let arguments = json!({"name": "Harbor", "code": prompt["join_code"]});
    let joined = invoke(&server, &joiner, "join_space", arguments, NEWEST_VERSION).await;

    assert_eq!(route["news"]["items"][0]["task_id"], task, "{route}");
    assert_told_once(&fetched, &task);
    assert_told_once(&joined, &task);
    server.stop().await;
}

#[tokio::test]
async fn tool_answer_tells_others_work_after_start_that_did_not_ask() {
    let (server, person, reader) = tasks::setup().await;
    let task = others_task(&server, &person).await;
    let agent = named_agent_id(&server, &reader).await;

    let start = get(&server, &reader, "/session-start?space=team").await;
    let arrivals = get(&server, &reader, &format!("/agents/{agent}/arrivals")).await;
    let arguments = json!({"space_id": server.space_id()});
    let answer = invoke(&server, &reader, "list_members", arguments, NEWEST_VERSION).await;

    for quiet in [start, arrivals] {
        assert!(quiet.get("news").is_none(), "{quiet}");
        assert!(!quiet.to_string().contains(HEADING), "{quiet}");
    }
    let told = &answer["structuredContent"]["news"];
    assert_eq!(told["items"][0]["task_id"], task, "{answer}");
    let blocks = answer["content"].as_array().unwrap();
    let last = blocks.last().unwrap()["text"].as_str().unwrap();
    assert!(last.starts_with(HEADING), "{answer}");
    server.stop().await;
}

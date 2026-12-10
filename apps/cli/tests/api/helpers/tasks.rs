use std::process::Output;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::{Server, create, mcp_path, output_args, space_path};

pub const AGENT_FILE_BYTES: &str = "Scenario file\n";

pub async fn task_context() -> (Server, String, Value) {
    let server = Server::start().await;
    server.login().await;
    let space = create(&server, "Team", "Shared work").await;
    let agent = server.agent("Task agent").await;
    (server, space, agent)
}

pub async fn create_task(server: &Server, space: &str, agent: &Value, title: &str) -> Value {
    server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(space)),
            json!({"title": title}),
            agent["access_token"].as_str(),
        )
        .await
        .clone()
}

pub async fn append_checkpoint(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    content: &str,
) -> String {
    let id = task["task_id"].as_str().unwrap();
    server
        .json(
            Method::POST,
            &format!("{}/tasks/{id}/checkpoints", space_path(space)),
            json!({"content": content}),
            agent["access_token"].as_str(),
        )
        .await["time"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn task_pages(server: &Server, command: &[&str], mode: &str) -> (Output, Output) {
    let first = server.run(&output_args(mode, command)).await;
    super::assert_success(&first);
    let hint = if mode == "json" {
        assert!(first.stderr.is_empty());
        super::next_command(&first).unwrap()
    } else {
        String::from_utf8(first.stderr.clone())
            .unwrap()
            .trim()
            .strip_prefix("Next page: ")
            .unwrap()
            .to_owned()
    };
    assert!(hint.contains(" --after "));
    assert_eq!(hint.ends_with(" --json"), mode == "json");
    assert!(hint.contains("--space 'team/"));
    let last = super::run_list_hint(server, &hint).await;
    super::assert_success(&last);
    assert!(last.stderr.is_empty());
    assert!(super::next_command(&last).is_none());
    (first, last)
}

pub fn assert_task_error(output: &Output, mode: &str, code: &str) {
    let exit = if code == "validation.failed" { 2 } else { 4 };
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["exit_code"], exit);
        assert!(
            error["detail"]
                .as_str()
                .is_some_and(|detail| !detail.is_empty())
        );
        if code == "validation.failed" {
            assert!(!error["errors"].as_array().unwrap().is_empty());
        }
    } else {
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with(&format!("{code} (exit {exit}): "))
        );
    }
}

pub async fn read_task(server: &Server, space: &str, key: &str) -> Value {
    server
        .json(
            Method::GET,
            &format!("{}/tasks/{key}", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await
        .clone()
}

pub async fn task_with_agent_files(
    server: &Server,
    space: &str,
    agent: &Value,
    title: &str,
    result: &str,
) -> Value {
    let task = create_task(server, space, agent, title).await;
    let id = task["task_id"].as_str().unwrap();
    server
        .json(
            Method::PATCH,
            &format!("{}/tasks/{id}", space_path(space)),
            json!({"result": result}),
            agent["access_token"].as_str(),
        )
        .await;
    let first = upload_task_agent_file(server, space, &task, agent, "report.txt").await;
    let second = upload_task_agent_file(server, space, &task, agent, "chart.csv").await;
    register_task_agent_file(server, space, &task, agent, "pending.txt").await;
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    assert_eq!(read["files"], json!([first, second]));
    assert_eq!(read["result"], result);
    read
}

pub async fn task_after_takeover(
    server: &Server,
    space: &str,
    agent: &Value,
    title: &str,
    result: &str,
) -> Value {
    let task = task_with_agent_files(server, space, agent, title, result).await;
    let peer = server.agent("Continuing agent").await;
    take_over_task(server, &task, &peer).await;
    upload_task_agent_file(server, space, &task, &peer, "continued.txt").await;
    update_task(
        server,
        &task,
        &peer,
        json!({"state":"waiting","state_reason":"Awaiting review"}),
    )
    .await;
    read_task(server, space, task["key"].as_str().unwrap()).await
}

pub async fn take_over_task(server: &Server, task: &Value, agent: &Value) {
    call_task_tool(server, task, agent, "claim_task", json!({})).await;
}

pub async fn update_task(server: &Server, task: &Value, agent: &Value, changes: Value) {
    call_task_tool(server, task, agent, "update_task", changes).await;
}

pub async fn task_id_from_show(server: &Server, space: &str, key: &str, mode: &str) -> String {
    let output = server
        .run(&output_args(mode, &["task", "show", key, "--space", space]))
        .await;
    super::assert_success(&output);
    assert!(output.stderr.is_empty());
    if mode == "json" {
        return super::body(&output)["task_id"].as_str().unwrap().to_owned();
    }
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Task ID: "))
        .unwrap()
        .to_owned()
}

pub async fn assert_waiting_task_listed(server: &Server, space: &str) {
    let agent = server.agent("Waiting agent").await;
    let task = create_task(server, space, &agent, "Awaiting a person").await;
    update_task(
        server,
        &task,
        &agent,
        json!({"state":"waiting","state_reason":"Awaiting answer"}),
    )
    .await;
    for filter in [vec!["--own-open"], vec!["--state", "waiting"]] {
        let mut args = vec!["task", "list", "--space", space, "--json"];
        args.extend(filter);
        let listed = server.run(&args).await;
        super::assert_success(&listed);
        assert_eq!(super::list_items(&listed).len(), 1);
        assert_eq!(super::list_items(&listed)[0]["state"], "waiting");
        assert_eq!(super::list_items(&listed)[0]["holder"], "Waiting agent");
        assert_eq!(
            super::list_items(&listed)[0]["state_reason"],
            "Awaiting answer"
        );
    }
}

async fn call_task_tool(
    server: &Server,
    task: &Value,
    agent: &Value,
    tool: &str,
    mut arguments: Value,
) {
    arguments["task_id"] = task["task_id"].clone();
    let response = server
        .client
        .post(format!("{}{}", server.url, mcp_path()))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", tool)
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion":"2026-07-28",
                    "io.modelcontextprotocol/clientInfo":{"name":"integration","version":"1"},
                    "io.modelcontextprotocol/clientCapabilities":{}
                },
                "name":tool,"arguments":arguments
            }}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["result"]["isError"], false, "{body}");
    assert_eq!(
        body["result"]["structuredContent"]["task_id"],
        task["task_id"]
    );
}

async fn register_task_agent_file(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    file_name: &str,
) -> Value {
    let id = task["task_id"].as_str().unwrap();
    let answer = server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(space)),
        json!({"name": file_name, "description": "Completed file", "size": AGENT_FILE_BYTES.len()}),
        agent["access_token"].as_str()).await;
    assert_eq!(answer["state"], "open");
    assert_eq!(answer["received"], 0);
    answer
}

async fn upload_task_agent_file(
    server: &Server,
    space: &str,
    task: &Value,
    agent: &Value,
    file_name: &str,
) -> Value {
    let id = task["task_id"].as_str().unwrap();
    let answer = server.json(Method::POST, &format!("{}/tasks/{id}/upload", space_path(space)),
        json!({"name": file_name, "description": "Completed file", "size": AGENT_FILE_BYTES.len(),
               "content": AGENT_FILE_BYTES, "encoding": "utf-8"}), agent["access_token"].as_str()).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(answer["name"], file_name);
    assert_eq!(answer["size"], AGENT_FILE_BYTES.len());
    let read = read_task(server, space, task["key"].as_str().unwrap()).await;
    let file = read["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["key"] == answer["key"])
        .unwrap()
        .clone();
    assert_eq!(file["id"], answer["id"]);
    assert_eq!(file["file_name"], file_name);
    assert_eq!(file["summary"], answer["description"]);
    assert_eq!(file["size"], answer["size"]);
    assert_eq!(file["created_at"], answer["created_at"]);
    assert_eq!(file["completed_at"], answer["completed_at"]);
    file
}

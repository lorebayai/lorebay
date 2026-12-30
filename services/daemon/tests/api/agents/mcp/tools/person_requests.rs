use reqwest::{Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, Server, VERSION_HEADER, call, call_error, list_page,
    request_body, request_key,
};
use crate::knowledge::helpers::{CONTENT_LIMIT, padded_body};
use crate::requests::person_requests::helpers::{self as person_requests, requests_path};
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn call_create_person_request_accepts_content_at_size_limit() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Large request").await;
    let target = "\u{1f600}".repeat(200);
    person_requests::seed(&server, &person, &target).await;
    let body = escaped_person_request(&task);
    assert!(body.len() > 500_000);
    let response = raw(
        &server,
        &agent,
        "tools/call",
        padded_body(body, MCP_BODY_LIMIT),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let result = response.json::<Value>().await.unwrap()["result"].clone();
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["task_title"], "Large request");
    let stored = person_requests::read(&server, &person, &request_key(1)).await;
    assert_eq!(
        stored["proposals"][0]["new_content"],
        "🚀".repeat(CONTENT_LIMIT)
    );
    assert_eq!(stored["proposals"][0]["new_path"], "\u{1f601}".repeat(200));
    assert_eq!(
        stored["proposals"][0]["new_summary"],
        "\u{1f600}".repeat(120)
    );
    assert_mcp_request_text_limits(&server, &agent, &task).await;
    for method in ["tools/call", "tools/list"] {
        let body = if method == "tools/call" {
            escaped_person_request(&task)
        } else {
            request_body(method, NEWEST_VERSION).to_string()
        };
        assert_eq!(
            raw(
                &server,
                &agent,
                method,
                padded_body(body, MCP_BODY_LIMIT + 1)
            )
            .await
            .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
    let oversized = json!({"task_id":task["task_id"],"rationale":"Improve the guide","action":"create","path":"Too large","summary":"Summary","content":"x".repeat(CONTENT_LIMIT+1)});
    let error = call_error(&server, &agent, "propose_knowledge", oversized).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "content");
    assert_eq!(
        list_page(&server, &person, &requests_path(), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    server.stop().await;
}

const MCP_BODY_LIMIT: usize =
    12 * (200 * (4_000 + 200) + 50 * 200 + 2_000) + 64 * 1024 + 1024 * (200 + 50) + 40 * 200 * 100;

fn escaped_person_request(task: &Value) -> String {
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("propose_knowledge");
    body["params"]["arguments"] = json!({"rationale":"Improve the guide", "task_id":task["task_id"], "action":"change","version":1, "target_path":"TARGET", "path":"NAME", "summary":"SUMMARY", "content":"CONTENT"});
    body.to_string()
        .replace(
            "\"TARGET\"",
            &format!("\"{}\"", "\\ud83d\\ude00".repeat(200)),
        )
        .replace("\"NAME\"", &format!("\"{}\"", "\\ud83d\\ude01".repeat(200)))
        .replace(
            "\"SUMMARY\"",
            &format!("\"{}\"", "\\ud83d\\ude00".repeat(120)),
        )
        .replace(
            "\"CONTENT\"",
            &format!("\"{}\"", "\\ud83d\\ude80".repeat(CONTENT_LIMIT)),
        )
}

async fn raw(server: &Server, agent: &Value, method: &str, body: String) -> Response {
    let mut request = server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", method);
    if method == "tools/call" {
        let parsed: Value = serde_json::from_str(&body).unwrap();
        request = request.header("mcp-name", parsed["params"]["name"].as_str().unwrap());
    }
    request.body(body).send().await.unwrap()
}

async fn assert_mcp_request_text_limits(server: &Server, agent: &Value, task: &Value) {
    for (ch, replacement) in [("a", "b"), ("🚀", "é")] {
        let args = json!({"action":"create","path":format!("Guide-{ch}"),"summary":ch,"content":ch.repeat(CONTENT_LIMIT),"task_id":task["task_id"]});
        let mut args = args;
        args["rationale"] = json!("Improve the guide");
        let created = call(server, agent, "propose_knowledge", args).await;
        let proposal_id = &created["proposal_ids"][0];
        let stored = person_requests::read(server, agent, &request_key(1)).await;
        let rows = stored["proposals"].as_array().unwrap();
        let row = rows.iter().find(|row| row["id"] == *proposal_id).unwrap();
        assert_eq!(row["new_summary"], ch);
        assert_eq!(row["new_content"], ch.repeat(CONTENT_LIMIT));
        let input = json!({"summary":ch.repeat(120),"content":format!("{replacement}{}", ch.repeat(CONTENT_LIMIT - 1))});
        let mut args = input.clone();
        args["request_id"] = created["id"].clone();
        args["proposal_id"] = created["proposal_ids"][0].clone();
        call(server, agent, "revise_request", args).await;
        let stored = person_requests::read(server, agent, &request_key(1)).await;
        let rows = stored["proposals"].as_array().unwrap();
        let row = rows.iter().find(|row| row["id"] == *proposal_id).unwrap();
        assert_eq!(row["new_summary"], input["summary"]);
        assert_eq!(row["new_content"], input["content"]);
    }
}

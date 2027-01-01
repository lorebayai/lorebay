use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, Server, VERSION_HEADER, authorize_for, call, call_error,
    create_space, list_page, request, request_body, request_key,
};
use crate::knowledge::helpers::{CONTENT_LIMIT, padded_body};
use crate::requests::person_requests::helpers::{self as person_requests, requests_path};
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn ask_question_offers_form_when_tool_shows_forms() {
    let (server, _, agent) = tasks::setup().await;
    let task = call(
        &server,
        &agent,
        "start_task",
        json!({"title":"Plan the route"}),
    )
    .await;
    let body = form_request(
        "ask_question",
        json!({"question":"Which route?", "task_id":task["task_id"], "options":[{"label":"East"},{"label":"West"}],
            "why":"The west road closes for repairs.", "meanwhile":"Prepare the packing list.",
            "if_no_answer":{"text":"Take the east road.", "by":"2099-01-02T03:04:05Z"}}),
    );
    let offered = form_invoke(&server, &agent, &body).await;
    assert_eq!(offered["resultType"], "input_required", "{offered}");
    let form = &offered["inputRequests"]["answer"];
    assert_eq!(form["method"], "elicitation/create");
    assert_eq!(form["params"]["mode"], "form");
    assert!(
        form["params"]["message"]
            .as_str()
            .unwrap()
            .contains("Which route?")
    );
    assert!(
        form["params"]["message"]
            .as_str()
            .unwrap()
            .contains("Plan the route")
    );
    let message = form["params"]["message"].as_str().unwrap();
    for context in [
        "The west road closes for repairs.",
        "Prepare the packing list.",
        "Take the east road.",
        "2099-01-02T03:04:05.000Z",
    ] {
        assert!(message.contains(context), "{message}");
    }
    let schema = &form["params"]["requestedSchema"];
    assert_eq!(schema["required"], json!(["answer"]));
    assert!(schema["properties"]["answer"].get("default").is_none());
    assert_eq!(schema["properties"]["answer"]["oneOf"][2]["const"], "write");
    assert!(schema["properties"]["text"]["maxLength"].is_number());
    assert!(schema["properties"]["note"]["maxLength"].is_number());
    server.stop().await;
}

#[tokio::test]
async fn form_answer_retry_records_in_form_and_returns_full_text() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = form_request(
        "ask_question",
        json!({"question":"Which route?", "session_id":"form-round-trip", "options":[{"label":"East"},{"label":"West"}]}),
    );
    let offered = form_invoke(&server, &agent, &body).await;
    let choice = offered["inputRequests"]["answer"]["params"]["requestedSchema"]["properties"]["answer"]["oneOf"][0]["const"].clone();
    assert_blank_form(&server, &agent, (&body, &offered)).await;
    form_response(
        &mut body,
        &offered,
        "accept",
        json!({"answer":choice,"text":"Ignore these extra words","note":""}),
    );
    let mut tampered = body.clone();
    tampered["params"]["requestState"] = json!("tampered");
    assert_eq!(
        form_invoke(&server, &agent, &tampered).await["structuredContent"]["code"],
        "validation.failed"
    );
    let mut wrong_tool = form_request(
        "offer_task",
        json!({"task_id":"019b0200-0000-7000-8000-000000000001", "to":"alice"}),
    );
    form_response(&mut wrong_tool, &offered, "cancel", Value::Null);
    assert_eq!(
        form_invoke(&server, &agent, &wrong_tool).await["structuredContent"]["code"],
        "validation.failed"
    );
    let pending = person_requests::read(&server, &person, &request_key(1)).await;
    assert_eq!(pending["status"], "pending");
    assert!(pending["resolution"].is_null());
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    let done = &result["structuredContent"];
    assert_eq!(done["status"], "resolved");
    assert_eq!(done["words"]["question"], "Which route?");
    assert!(
        done.get("space_context").is_some() || done.get("session_start").is_some(),
        "{done}"
    );
    assert_eq!(done["resolution"]["channel_code"], "form");
    assert!(
        done["resolution"]["channel"]
            .as_str()
            .unwrap()
            .starts_with("in a form in ")
    );
    assert_eq!(done["resolution"]["outcome"], "East");
    assert!(done["resolution"]["relay"]["quote"].is_null());
    let requests = list_page(&server, &person, &requests_path(), &[]).await;
    assert_eq!(requests["items"].as_array().unwrap().len(), 1);
    server.stop().await;
}

#[tokio::test]
async fn form_answer_preserves_sanitization_warnings() {
    let (server, _, agent) = tasks::setup().await;
    let mut body = form_request(
        "ask_question",
        json!({"question":"Which route? password=secret12", "why":"Road repairs.<!--hidden-->",
            "options":[{"label":"East<!--hidden-->"},{"label":"West"}]}),
    );
    let offered = form_invoke(&server, &agent, &body).await;
    let prompt = offered["inputRequests"]["answer"]["params"]["message"]
        .as_str()
        .unwrap();
    for warning in [
        "1 secret removed from R-1's question; rotate it.",
        "Hidden text removed from R-1's question: 2 HTML comments.",
    ] {
        assert!(prompt.contains(warning), "{prompt}");
    }
    form_response(
        &mut body,
        &offered,
        "accept",
        json!({"answer":"write", "text":"Take the east road.<!--hidden-->", "note":"password=secret12"}),
    );
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    let done = &result["structuredContent"];
    assert_eq!(done["status"], "resolved");
    assert_eq!(done["resolution"]["outcome"], "Take the east road.");
    assert_eq!(
        done["resolution"]["relay"]["quote"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(
        done["removed"],
        json!([
            "Hidden text removed from R-1's answer: 1 HTML comment.",
            "1 secret removed from the form's note; rotate it."
        ])
    );
    server.stop().await;
}

#[tokio::test]
async fn form_cancel_records_nothing() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = form_request("ask_question", json!({"question":"Which route?"}));
    let offered = form_invoke(&server, &agent, &body).await;
    form_response(&mut body, &offered, "cancel", Value::Null);
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["status"], "pending");
    let read = person_requests::read(&server, &person, &request_key(1)).await;
    assert!(read["resolution"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn form_retry_gives_outcome_when_answered_elsewhere() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = form_request("ask_question", json!({"question":"Which route?"}));
    let offered = form_invoke(&server, &agent, &body).await;
    let path = format!("{}/{}/answer", requests_path(), request_key(1));
    let answer = request(
        &server,
        &person,
        Method::POST,
        &path,
        json!({"text":"Take the coastal route."}),
    )
    .await;
    assert_eq!(answer.status(), StatusCode::OK);
    form_response(
        &mut body,
        &offered,
        "accept",
        json!({"answer":"write", "text":"Go inland."}),
    );
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["resolution"]["outcome"],
        "Take the coastal route."
    );
    assert!(
        result["structuredContent"]["say"]
            .as_str()
            .unwrap()
            .contains("Take the coastal route.")
    );
    assert!(result["structuredContent"]["resolution"]["relay"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn form_retry_gives_read_only_sentence_when_space_held() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = form_request("ask_question", json!({"question":"Which route?"}));
    let offered = form_invoke(&server, &agent, &body).await;
    let space = call(&server, &agent, "get_space", json!({})).await;
    server
        .set_test_space_hold(
            space["namespace"]["id"].as_str().unwrap(),
            Some(space["id"].as_str().unwrap().parse().unwrap()),
            Some("review_required"),
        )
        .await
        .unwrap();
    form_response(
        &mut body,
        &offered,
        "accept",
        json!({"answer":"write", "text":"Go inland."}),
    );
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    let read = person_requests::read(&server, &person, &request_key(1)).await;
    assert_eq!(
        result["structuredContent"]["say"],
        read["held_space_detail"]
    );
    assert_eq!(read["status"], "pending");
    assert!(read["resolution"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn ask_question_keeps_ordinary_result_when_tool_shows_cards_or_text() {
    let (server, _, agent) = tasks::setup().await;
    for (question, capabilities) in [
        (
            "Which route?",
            json!({"extensions":{"io.modelcontextprotocol/ui":{}}, "elicitation":{"form":{}}}),
        ),
        ("Which day?", json!({})),
    ] {
        let mut body = form_request("ask_question", json!({"question":question}));
        body["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"] = capabilities;
        let result = form_invoke(&server, &agent, &body).await;
        assert_eq!(result["isError"], false, "{result}");
        assert!(result.get("inputRequests").is_none());
        assert_eq!(result["structuredContent"]["words"]["question"], question);
        assert!(result["structuredContent"]["short_link"].is_string());
    }
    server.stop().await;
}

fn elicit_request(tool: &str, arguments: Value, elicitation: Value) -> Value {
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!(tool);
    body["params"]["arguments"] = arguments;
    body["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"] =
        json!({"elicitation": elicitation});
    body
}

fn form_request(tool: &str, arguments: Value) -> Value {
    elicit_request(tool, arguments, json!({"form":{}}))
}

fn url_request(tool: &str, arguments: Value) -> Value {
    elicit_request(tool, arguments, json!({"form":{}, "url":{}}))
}

fn open_response(body: &mut Value, offered: &Value, action: &str) {
    body["params"]["requestState"] = offered["requestState"].clone();
    body["params"]["inputResponses"] = json!({"open":{"action":action}});
}

fn form_response(body: &mut Value, offered: &Value, action: &str, content: Value) {
    body["params"]["requestState"] = offered["requestState"].clone();
    body["params"]["inputResponses"] = json!({"answer":{"action":action, "content":content}});
}

async fn form_invoke(server: &Server, agent: &Value, body: &Value) -> Value {
    let response = raw(server, agent, "tools/call", body.to_string()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    assert!(body.get("error").is_none(), "{body}");
    body["result"].clone()
}

async fn assert_blank_form(server: &Server, agent: &Value, (body, offered): (&Value, &Value)) {
    let mut blank = body.clone();
    form_response(
        &mut blank,
        offered,
        "accept",
        json!({"answer":"write", "text":"  "}),
    );
    let again = form_invoke(server, agent, &blank).await;
    assert_eq!(again["resultType"], "input_required", "{again}");
    assert!(
        again["inputRequests"]["answer"]["params"]["message"]
            .as_str()
            .unwrap()
            .contains("Write my own answer needs your text.")
    );
}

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

#[tokio::test]
async fn ask_approval_opens_request_page_and_offers_no_form() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = url_request(
        "ask_approval",
        json!({"action":"Deploy", "session_id":"open-approval"}),
    );
    let offered = form_invoke(&server, &agent, &body).await;
    assert_eq!(offered["resultType"], "input_required", "{offered}");
    assert!(
        offered["inputRequests"].get("answer").is_none(),
        "{offered}"
    );
    let open = &offered["inputRequests"]["open"];
    assert_eq!(open["method"], "elicitation/create");
    assert_eq!(open["params"]["mode"], "url");
    let opened_url = open["params"]["url"].as_str().unwrap().to_owned();
    assert!(
        open["params"]["message"]
            .as_str()
            .unwrap()
            .contains("Open in Lorebay")
    );
    let elicitation_id = open["params"]["elicitationId"].as_str().unwrap().to_owned();

    open_response(&mut body, &offered, "accept");
    let result = form_invoke(&server, &agent, &body).await;
    assert_eq!(result["isError"], false, "{result}");
    let done = &result["structuredContent"];
    assert_eq!(done["id"], elicitation_id);
    assert_eq!(done["status"], "pending");
    assert_eq!(done["words"]["action"], "Deploy");
    assert!(done["say"].as_str().unwrap().contains(&opened_url));

    let items = list_page(&server, &person, &requests_path(), &[]).await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "approval");

    let q_offered = form_invoke(
        &server,
        &agent,
        &url_request("ask_question", json!({"question":"Which route?"})),
    )
    .await;
    let mut cross_tool = url_request("ask_approval", json!({"action":"Deploy"}));
    form_response(
        &mut cross_tool,
        &q_offered,
        "accept",
        json!({"answer":"write","text":"Yes"}),
    );
    assert_eq!(
        form_invoke(&server, &agent, &cross_tool).await["structuredContent"]["code"],
        "validation.failed"
    );
    server.stop().await;
}

#[tokio::test]
async fn refused_form_answer_opens_request_page() {
    let (server, person, agent) = tasks::setup().await;
    let mut body = url_request(
        "ask_question",
        json!({"question":"Which route?", "options":[{"label":"East"},{"label":"West"}]}),
    );
    let offered = form_invoke(&server, &agent, &body).await;
    let choice = offered["inputRequests"]["answer"]["params"]["requestedSchema"]["properties"]
        ["answer"]["oneOf"][0]["const"]
        .clone();
    form_response(&mut body, &offered, "accept", json!({"answer":choice}));
    let resolved = form_invoke(&server, &agent, &body).await;
    let req_id = resolved["structuredContent"]["id"].as_str().unwrap();
    let stored = person_requests::read(&server, &person, &request_key(1)).await;
    let decision = stored["resolution"]["not_me"]["decision"].clone();

    let undo_path = format!("{}/{}/not-me", requests_path(), request_key(1));
    let undone = request(
        &server,
        &person,
        Method::POST,
        &undo_path,
        json!({"decision":decision}),
    )
    .await;
    assert_eq!(undone.status(), StatusCode::OK);

    let mut retry_body = url_request("ask_question", json!({"question":"Which route?"}));
    form_response(
        &mut retry_body,
        &offered,
        "accept",
        json!({"answer":"write", "text":"Go inland."}),
    );
    let refused_round = form_invoke(&server, &agent, &retry_body).await;
    assert_eq!(
        refused_round["resultType"], "input_required",
        "{refused_round}"
    );
    let open = &refused_round["inputRequests"]["open"];
    assert_eq!(open["method"], "elicitation/create");
    assert_eq!(open["params"]["mode"], "url");
    assert!(open["params"]["url"].as_str().unwrap().contains("R-1"));

    open_response(&mut retry_body, &refused_round, "accept");
    let final_result = form_invoke(&server, &agent, &retry_body).await;
    assert_eq!(final_result["isError"], false, "{final_result}");
    let say = final_result["structuredContent"]["say"].as_str().unwrap();
    assert!(!say.contains("Open in Lorebay:"), "{say}");

    let read = call(&server, &agent, "get_request", json!({"request_id":req_id})).await;
    assert_eq!(read["status"], "pending");
    assert!(read["resolution"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn open_round_keeps_text_without_url_support_page_or_cli_only_approval() {
    let (server, _, agent) = tasks::setup().await;
    let no_url = form_invoke(
        &server,
        &agent,
        &form_request("ask_approval", json!({"action":"Deploy"})),
    )
    .await;
    assert_eq!(no_url["isError"], false, "{no_url}");
    assert!(no_url.get("inputRequests").is_none(), "{no_url}");
    assert_eq!(no_url["structuredContent"]["words"]["action"], "Deploy");

    let token_ask = form_invoke(
        &server,
        &agent,
        &url_request(
            "ask_approval",
            json!({
                "operation": "create_token",
                "arguments": {"name":"release-script","space":SPACE,"can":"read","expires":"30d"}
            }),
        ),
    )
    .await;
    assert_eq!(token_ask["isError"], false, "{token_ask}");
    assert!(token_ask.get("inputRequests").is_none(), "{token_ask}");
    assert_eq!(token_ask["structuredContent"]["outcome"], "waiting");
    server.stop().await;
    assert_propose_keeps_text_without_web_process().await;
}

async fn assert_propose_keeps_text_without_web_process() {
    let no_web = Server::configured(|config| {
        config.as_object_mut().unwrap().remove("web_process_url");
    })
    .await;
    let alice = no_web.tokens().await;
    create_space(&no_web, &alice, SPACE).await;
    let no_web_agent = authorize_for(&no_web, &alice, "Harbor").await;
    let task = call(
        &no_web,
        &no_web_agent,
        "start_task",
        json!({"title":"Write guide"}),
    )
    .await;
    let proposed = form_invoke(
        &no_web,
        &no_web_agent,
        &url_request(
            "propose_knowledge",
            json!({
                "task_id": task["task_id"],
                "rationale": "Improve the guide",
                "action": "create",
                "path": "Team guide",
                "summary": "Summary",
                "content": "Guide body"
            }),
        ),
    )
    .await;
    assert_eq!(proposed["isError"], false, "{proposed}");
    assert!(proposed.get("inputRequests").is_none(), "{proposed}");
    let req_id = proposed["structuredContent"]["id"].as_str().unwrap();
    let read = call(
        &no_web,
        &no_web_agent,
        "get_request",
        json!({"request_id":req_id}),
    )
    .await;
    assert_eq!(read["status"], "pending");
    assert!(!read["waits_on"].is_null());
    no_web.stop().await;
}

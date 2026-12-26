use lorebay_http::ApiTime;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    ACCEPT_TYPES, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, VERSION_HEADER,
    authorize_for, call, call_error, create_space, join_agent_in_space, knowledge_key, list_page,
    login, namespace_path, namespace_space_path, request, request_body, request_key, task_key,
    without_marks,
};
use crate::knowledge::helpers::{
    CONTENT_LIMIT, body as knowledge_body, create as create_knowledge, knowledge_path, padded_body,
    text_refusals,
};
use crate::requests::person_requests::helpers::{self as person_requests, requests_path};
use crate::tasks::helpers::{self as tasks, SPACE};

async fn two_people_without_step_up() -> Server {
    Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["release"]["step_up"] = json!(false),
    )
    .await
}

#[tokio::test]
async fn call_create_person_request_returns_task_title_and_pending_person_request() {
    let (server, person, agent) = tasks::setup_on(two_people_without_step_up().await).await;
    let task = tasks::create(&server, &agent, SPACE, "Improve guide").await;
    let existing = person_requests::seed(&server, &person, "Existing").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"], "state":"done", "result":{"headline":"Done"}}),
    )
    .await;
    for (index, body) in [
        person_requests::creation("New guide"),
        json!({"action":"change","version":1, "target_path":"Existing", "path":"Renamed", "summary":"New summary", "content":"New content"}),
        json!({"action":"delete","version":1, "target_entry_id":existing["id"]}),
    ].into_iter().enumerate() {
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        arguments["rationale"] = json!("Improve the guide");
        let result = call(&server, &agent, "propose_knowledge", arguments).await;
        assert_eq!(result["task_title"], "Improve guide");
        assert_eq!(result["status"], "pending");
        assert_eq!(result["requester_agent_name"], "Research agent");
        assert_eq!(result["requested_by"], "alice");
        assert_eq!(result["from_task_key"], task_key(1));
        let key = request_key(1);
        let mut read = person_requests::read(&server, &agent, &key).await;
        assert_eq!(read["proposals"].as_array().unwrap().len(), index + 1);
        read["proposal_ids"] = json!([read["proposals"][index]["id"]]);
        read["task_title"] = json!("Improve guide");
        read["space"] = json!({
            "id": server.space_id(), "slug": SPACE, "name": "Team",
            "state": "active", "archived_by": null, "archived_at": null, "hold": null,
        });
        read["from_task_id"] = task["task_id"].clone();
        assert_eq!(result, without_marks(read));
    }
    assert_eq!(
        person_requests::entry(&server, &person, &knowledge_key(1)).await["name"],
        "Existing"
    );
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["state"],
        "done"
    );
    assert_invalid_person_requests(&server, &agent, &task).await;
    assert_eq!(
        list_page(&server, &person, &requests_path(), &[]).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_mcp_proposal_contract(&server, &person, &agent, &task).await;
    assert_mcp_rule_proposals(&server, &person, &agent, &task).await;
    ask_contract(&server, &person, &agent).await;
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "the MCP ask contract includes keyed replay, shared input validation and task readback"
)]
async fn ask_contract(server: &Server, person: &Value, agent: &Value) {
    let task = tasks::create(server, agent, SPACE, "Ask the person").await;
    let bob = login(server, "bob").await;
    tasks::space_member(server, person, Method::POST, "contributor").await;
    let people = list_page(server, person, &namespace_path("/people"), &[]).await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"];
    let mut input = json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":to,"question":"Which region?","options":[{"label":"West"},{"label":"East","recommended":true}],"why":"Choose a region","if_no_answer":{"text":"Keep paused","by":"2030-01-01T00:00:00Z"},"idempotency_key":uuid::Uuid::now_v7()});
    let ordinary = call(server, agent, "ask_question", input.clone()).await;
    assert_eq!(
        ordinary["words"]["if_no_answer"]["by"],
        "2030-01-01T00:00:00.000Z"
    );
    for bad in ["2030-01-01T00:00:00+02:00", "2026-12-15T23:59:60Z"] {
        let mut refused = input.clone();
        refused["idempotency_key"] = json!(uuid::Uuid::now_v7());
        refused["if_no_answer"]["by"] = json!(bad);
        let error = call_error(server, agent, "ask_question", refused).await;
        assert_eq!(error["errors"][0]["field"], "if_no_answer.by");
        assert_eq!(
            error["errors"][0]["detail"],
            "`if_no_answer.by` must be a UTC time, such as 2026-12-24T09:00:00Z."
        );
    }
    assert_eq!(ordinary["outcome"], "done");
    assert_eq!(ordinary["blocking"], false);
    assert!(ordinary["say"].is_string());
    assert_eq!(ordinary["words"]["options"][0]["label"], "East");
    assert_eq!(ordinary["words"]["options"][0]["recommended"], true);
    assert_eq!(ordinary["words"]["if_no_answer"]["text"], "Keep paused");
    assert_eq!(
        call(
            server,
            agent,
            "get_task",
            json!({"task_id":task["task_id"]})
        )
        .await["state"],
        "working"
    );
    let repeated = call(server, agent, "ask_question", input.clone()).await;
    assert_eq!(ordinary["id"], repeated["id"]);
    assert!(repeated.get("say").is_none());
    input["wait"] = json!(true);
    assert_eq!(
        call_error(server, agent, "ask_question", input.clone()).await["code"],
        "idempotency.key_reused"
    );
    input["idempotency_key"] = json!(uuid::Uuid::now_v7());
    let question = call(server, agent, "ask_question", input.clone()).await;
    assert_eq!(question["blocking"], true);
    let approval_input = json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":to,"action":"Deploy","values":[{"name":"Region","value":"East"}],"idempotency_key":uuid::Uuid::now_v7()});
    let approval = call(server, agent, "ask_approval", approval_input.clone()).await;
    assert_eq!(approval["outcome"], "done");
    assert_eq!(approval["words"]["values"][0]["name"], "Region");
    assert_eq!(approval["words"]["values"][0]["value"], "East");
    assert_eq!(
        call(server, agent, "ask_approval", approval_input.clone()).await["id"],
        approval["id"]
    );
    let waiting = call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(waiting["state"], "waiting");
    assert!(waiting["state_reason"].is_null());
    assert_eq!(waiting["waiting_requests"][0]["id"], question["id"]);
    assert_eq!(waiting["waiting_requests"][1]["id"], approval["id"]);
    assert!(question["short_link"].is_string());
    assert_eq!(
        waiting["waiting_requests"][0]["short_link"],
        question["short_link"]
    );
    assert!(
        serde_json::from_value::<ApiTime>(waiting["waiting_requests"][0]["asked_at"].clone())
            .is_ok()
    );
    let listed = call(
        server,
        agent,
        "list_tasks",
        json!({"space_id": server.space_id()}),
    )
    .await;
    let listed_waiting = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["task_id"] == task["task_id"])
        .unwrap();
    assert_eq!(listed_waiting["waiting_request"]["id"], question["id"]);
    assert_eq!(
        listed_waiting["waiting_request"]["short_link"],
        question["short_link"]
    );
    assert!(
        serde_json::from_value::<ApiTime>(listed_waiting["waiting_request"]["asked_at"].clone())
            .is_ok()
    );
    let requests = namespace_space_path(SPACE) + "/requests";
    let response = request(
        server,
        &bob,
        Method::POST,
        &format!("{requests}/{}/answer", question["id"].as_str().unwrap()),
        json!({"text":"East"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        call(
            server,
            agent,
            "get_task",
            json!({"task_id":task["task_id"]})
        )
        .await["state"],
        "waiting"
    );
    let path = format!("{requests}/{}/approve", approval["id"].as_str().unwrap());
    let response = server.browser_post("bob", &path, &json!({})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let working = call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(working["state"], "working");
    assert_eq!(working["holder"], waiting["holder"]);
    let open = working["waiting_requests"].as_array().unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["id"], ordinary["id"]);
    assert_eq!(open[0]["blocking"], false);
    for (name, mut bad, field, value) in [
        (
            "ask_question",
            input.clone(),
            "options",
            json!([{"label":5}]),
        ),
        (
            "ask_question",
            input.clone(),
            "if_no_answer",
            json!({"text":"Paused"}),
        ),
        (
            "ask_approval",
            approval_input.clone(),
            "values",
            json!([{"name":"Region"}]),
        ),
        ("ask_approval", approval_input.clone(), "wait", json!(true)),
    ] {
        bad[field] = value;
        assert_eq!(
            call_error(server, agent, name, bad).await["code"],
            "validation.failed"
        );
    }
    let catalog = raw(
        server,
        agent,
        "tools/list",
        request_body("tools/list", NEWEST_VERSION).to_string(),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    for name in ["ask_question", "ask_approval"] {
        let tool = catalog["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap();
        assert_eq!(
            tool["_meta"]["ui"]["resourceUri"],
            "ui://requests/request-card.html"
        );
        assert_eq!(tool["annotations"]["readOnlyHint"], false);
    }
}

#[tokio::test]
async fn call_create_person_request_fails_when_task_belongs_to_another_party() {
    let (server, person, agent) = tasks::setup().await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let other = authorize_for(&server, &bob, "Other party").await;
    let task = tasks::create(&server, &agent, SPACE, "Private write target").await;
    let mut arguments = person_requests::creation("Forbidden");
    arguments["task_id"] = task["task_id"].clone();
    arguments["rationale"] = json!("Improve the guide");
    assert_eq!(
        call_error(&server, &other, "propose_knowledge", arguments).await["code"],
        "task.not_holder"
    );
    assert_eq!(
        list_page(&server, &person, &requests_path(), &[]).await["items"],
        json!([])
    );
    server.stop().await;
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

#[tokio::test]
async fn call_list_person_requests_matches_keyword() {
    let (server, person, agent) = tasks::setup().await;
    person_requests::seed(&server, &person, "Nested/Needle").await;
    for body in [
        person_requests::creation("Needle name"),
        json!({"action":"create", "path":"Other", "summary":"Needle summary", "content":"Body"}),
        json!({"action":"change","version":1, "target_key":knowledge_key(1), "content":"Body"}),
        json!({"action":"create", "path":"Unrelated", "summary":"Summary", "content":"Needle in content only"}),
    ] {
        person_requests::submit(&server, &person, body).await;
    }
    let question = call(
        &server,
        &agent,
        "ask_question",
        json!({"space_id":server.space_id(),"question":"Which Needle?", "options":[{"label":"East"},{"label":"West"}]}),
    )
    .await;
    let path = format!("{}/requests", namespace_space_path(server.space_id()));
    let mut arguments = json!({"space_id":server.space_id(), "keyword":"NEEDLE", "limit":1});
    let mut rows = Vec::new();
    loop {
        let mut page = call(&server, &agent, "list_requests", arguments.clone()).await;
        assert_keyword_page(&server, &agent, &path, &arguments, &mut page).await;
        rows.push(page["items"][0]["key"].clone());
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        assert!(rows.len() < 4);
        arguments["cursor"] = json!(cursor);
    }
    assert_eq!(
        rows,
        vec![
            question["key"].clone(),
            json!(request_key(3)),
            json!(request_key(2)),
            json!(request_key(1))
        ]
    );
    assert_invalid_filters(&server, &agent).await;
    server.stop().await;
}

async fn assert_keyword_page(
    server: &Server,
    agent: &Value,
    path: &str,
    arguments: &Value,
    page: &mut Value,
) {
    let mut query = vec![("keyword", "NEEDLE"), ("limit", "1")];
    if let Some(cursor) = arguments["cursor"].as_str() {
        query.push(("cursor", cursor));
    }
    let web = without_marks(list_page(server, agent, path, &query).await);
    page.as_object_mut().unwrap().remove("arrived");
    assert_eq!(*page, web);
    let item = &page["items"][0];
    for field in [
        "id",
        "key",
        "status",
        "proposals",
        "waits_on",
        "requested_by",
        "created_at",
    ] {
        assert!(item.get(field).is_some(), "{item}");
    }
    let read = call(
        server,
        agent,
        "get_request",
        json!({"request_id":item["id"]}),
    )
    .await;
    assert_eq!(item["space"], read["space"]);
    assert!(item.get("new_content").is_none());
}

#[tokio::test]
async fn call_list_person_requests_returns_only_matching_status() {
    let (server, person, agent) = tasks::setup().await;
    for name in ["Pending guide", "Approved guide", "Rejected guide"] {
        person_requests::submit(&server, &person, person_requests::creation(name)).await;
    }
    person_requests::approve(&server, &person, &request_key(2)).await;
    person_requests::reject(&server, &person, &request_key(3)).await;
    let path = format!("{}/requests", namespace_space_path(server.space_id()));
    for (status, keys) in [
        ("pending", vec![json!(request_key(1))]),
        (
            "resolved",
            vec![json!(request_key(3)), json!(request_key(2))],
        ),
    ] {
        let result = call(
            &server,
            &agent,
            "list_requests",
            json!({"space_id":server.space_id(),"status":status,"keyword":"guide"}),
        )
        .await;
        let web = without_marks(
            list_page(
                &server,
                &agent,
                &path,
                &[("status", status), ("keyword", "guide")],
            )
            .await,
        );
        assert_eq!(
            (&result["items"], &result["next_cursor"]),
            (&web["items"], &web["next_cursor"])
        );
        assert_eq!(
            result["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["key"].clone())
                .collect::<Vec<_>>(),
            keys
        );
        for row in result["items"].as_array().unwrap() {
            assert_eq!(row["status"], status);
        }
        if status == "resolved" {
            assert_eq!(result["items"][0]["proposals"][0]["status"], "rejected");
            assert_eq!(result["items"][1]["proposals"][0]["status"], "approved");
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn call_get_person_request_returns_rejection_reason() {
    let (server, person, agent) = tasks::setup().await;
    let guide = person_requests::seed(&server, &person, "Guide").await;
    let submitted = person_requests::submit(
        &server,
        &person,
        json!({"action":"change","version":1, "target_key":knowledge_key(1), "content":"Proposed content"}),
    )
    .await;
    let space = json!({
        "id": server.space_id(), "slug": SPACE, "name": "Team",
        "state": "active", "archived_by": null, "archived_at": null, "hold": null,
    });
    let arguments = json!({"request_id":submitted["id"]});
    let pending = call(&server, &agent, "get_request", arguments.clone()).await;
    assert_eq!(pending["proposals"][0]["outdated"], false);
    assert_eq!(pending["space"], space);
    assert_eq!(
        pending["target"],
        json!({"kind":"entry","id":guide["id"],"key":knowledge_key(1),"short_link":guide["short_link"],"path":"Guide","title":"Guide","version":guide["version"]})
    );
    assert!(serde_json::from_value::<ApiTime>(pending["created_at"].clone()).is_ok());
    person_requests::change_entry(
        &server,
        &person,
        &knowledge_key(1),
        json!({"content":"Direct change"}),
    )
    .await;
    let changed = call(&server, &agent, "get_request", arguments.clone()).await;
    assert_eq!(changed["proposals"][0]["outdated"], true);
    person_requests::reject(&server, &person, &request_key(1)).await;
    let rejected = call(&server, &agent, "get_request", arguments).await;
    assert_get_request_part5_once(&server, &agent, submitted["id"].as_str().unwrap()).await;
    let mut read = person_requests::read(&server, &person, &request_key(1)).await;
    read["space"] = space;
    read["from_task_id"] = Value::Null;
    assert_eq!(rejected, without_marks(read));
    assert_eq!(rejected["proposals"][0]["new_content"], "Proposed content");
    assert_eq!(rejected["proposals"][0]["status"], "rejected");
    assert_eq!(rejected["proposals"][0]["reject_reason"], "Superseded");
    assert_eq!(rejected["decided_by"], "alice");
    assert!(serde_json::from_value::<ApiTime>(rejected["decided_at"].clone()).is_ok());
    assert!(rejected["proposals"][0].get("outdated").is_none());
    assert_get_request_refusals(&server, &agent, submitted["id"].as_str().unwrap()).await;
    server.stop().await;
}

async fn assert_get_request_refusals(server: &Server, agent: &Value, request_id: &str) {
    assert_eq!(
        call_error(
            server,
            agent,
            "get_request",
            json!({"request_id":request_key(1)})
        )
        .await["code"],
        "not_found.generic"
    );
    assert_eq!(
        call_error(
            server,
            agent,
            "get_request",
            json!({"request_id":request_id, "unknown":"refused"})
        )
        .await["code"],
        "validation.failed"
    );
}

async fn assert_get_request_part5_once(server: &Server, agent: &Value, request_id: &str) {
    let first = call(
        server,
        agent,
        "get_request",
        json!({"request_id": request_id, "session_id": "s-req"}),
    )
    .await;
    assert!(
        first["space_context"]["rules"].is_array() && first["space_context"]["map"].is_object()
    );
    let second = call(
        server,
        agent,
        "get_request",
        json!({"request_id": request_id, "session_id": "s-req"}),
    )
    .await;
    assert!(second.get("space_context").is_none() && second.get("session_start").is_none());
}

const MCP_BODY_LIMIT: usize = 6 * 1024 * 1024 + 64 * 1024;

async fn assert_invalid_person_requests(server: &Server, agent: &Value, task: &Value) {
    assert_request_text_limits(server, agent, task).await;
    for body in [
        json!({"action":"invalid"}),
        json!({"action":"create", "path":"Missing content", "summary":"Summary"}),
        json!({"action":"create", "path":"", "summary":"Summary", "content":"Content"}),
        json!({"action":"create", "path":"x".repeat(201), "summary":"Summary", "content":"Content"}),
        json!({"action":"create", "path":"Guide", "summary":"Summary", "content":false}),
        json!({"action":"create", "path":"Guide", "summary":"Summary", "content":"Content", "target_entry_id":knowledge_key(1)}),
        json!({"action":"change","version":1, "target_entry_id":knowledge_key(1)}),
        json!({"action":"change","version":1, "target_entry_id":knowledge_key(1), "target_path":"Existing", "content":"Content"}),
        json!({"action":"delete"}),
        json!({"action":"delete","version":1, "target_entry_id":knowledge_key(1), "content":"Content"}),
        json!({"action":"delete","version":1, "target_entry_id":knowledge_key(1), "space":SPACE}),
        json!({"action":"delete","version":1, "target_entry_id":knowledge_key(1), "unknown":"refused"}),
    ] {
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        arguments["rationale"] = json!("Improve the guide");
        assert_eq!(
            call_error(server, agent, "propose_knowledge", arguments).await["code"],
            "validation.failed"
        );
    }
    for (body, field) in [
        (
            json!({"action":"create", "path":"Unused", "summary":"Summary\0", "content":"Content"}),
            "summary",
        ),
        (
            json!({"action":"create", "path":"Unused", "summary":"Summary", "content":"Content\0"}),
            "content",
        ),
        (
            json!({"action":"change","version":1, "target_entry_id":knowledge_key(1), "summary":"Summary\0"}),
            "summary",
        ),
        (
            json!({"action":"change","version":1, "target_entry_id":knowledge_key(1), "content":"Content\0"}),
            "content",
        ),
    ] {
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        arguments["rationale"] = json!("Improve the guide");
        let error = call_error(server, agent, "propose_knowledge", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
        assert_eq!(error["errors"][0]["detail"], "Must not contain NUL bytes.");
    }
}

async fn assert_invalid_filters(server: &Server, agent: &Value) {
    for (extra, field) in [
        (json!({"keyword":"Bad\0keyword"}), Some("keyword")),
        (json!({"keyword":""}), Some("keyword")),
        (json!({"keyword":"x".repeat(201)}), Some("keyword")),
        (json!({"status":"invalid"}), Some("status")),
        (json!({"limit":0}), None),
        (json!({"limit":101}), None),
        (json!({"cursor":"invalid"}), None),
        (json!({"status":false}), None),
        (json!({"unknown":"refused"}), None),
    ] {
        let mut arguments = json!({"space_id":server.space_id()});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let error = call_error(server, agent, "list_requests", arguments).await;
        assert!(error["code"].as_str().unwrap().eq("validation.failed"));
        if let Some(field) = field {
            assert_eq!(error["code"], "validation.failed");
            assert_eq!(error["errors"][0]["field"], field);
        }
    }
}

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

async fn assert_request_text_limits(server: &Server, agent: &Value, task: &Value) {
    let pending = person_requests::read(server, agent, &request_key(1)).await;
    for (extra, field, detail) in text_refusals() {
        for action in ["create", "change", "revise"] {
            let mut input = if action == "revise" {
                json!({"request_id":pending["id"],"proposal_id":pending["proposals"][0]["id"]})
            } else if action == "change" {
                json!({"action":"change","version":1,"target_path":"Existing","task_id":task["task_id"]})
            } else {
                let mut input = person_requests::creation("Unused");
                input["task_id"] = task["task_id"].clone();
                input
            };
            if action != "revise" {
                input["rationale"] = json!("Improve the guide");
            }
            input
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let tool = if action == "revise" {
                "revise_request"
            } else {
                "propose_knowledge"
            };
            let error = call_error(server, agent, tool, input).await;
            assert_eq!(error["code"], "validation.failed");
            assert_eq!(error["detail"], detail);
            assert_eq!(
                error["errors"][0],
                json!({"field":field,"code":"invalid","detail":detail})
            );
        }
    }
    assert_eq!(
        person_requests::read(server, agent, &request_key(1)).await,
        pending
    );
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

async fn assert_mcp_proposal_contract(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
) {
    assert_mcp_rationale_and_name(server, agent, task).await;
    let current = person_requests::change_entry(
        server,
        person,
        &knowledge_key(1),
        json!({"summary":"Current"}),
    )
    .await;
    for action in ["change", "delete"] {
        let mut arguments = json!({"task_id":task["task_id"],"action":action,"target_entry_id":current["id"],"version":1,"rationale":"Improve the guide"});
        if action == "change" {
            arguments["content"] = json!("New body");
        }
        let error = call_error(server, agent, "propose_knowledge", arguments).await;
        assert_eq!(error["code"], "knowledge.version_changed");
        assert!(
            error["detail"]
                .as_str()
                .unwrap()
                .contains(&format!("version {}", current["version"]))
        );
    }
    for arguments in [
        json!({"task_id":task["task_id"],"action":"create","version":1,"rationale":"Improve the guide","path":"Version on create","summary":"Summary","content":"Body"}),
        json!({"task_id":task["task_id"],"action":"change","rationale":"Improve the guide","target_entry_id":current["id"],"content":"Body"}),
    ] {
        let error = call_error(server, agent, "propose_knowledge", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "version");
    }
    let listed = call(
        server,
        agent,
        "list_requests",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(
        listed["items"][0]["proposals"][0]["rationale"],
        "Improve the guide"
    );
    let read = call(
        server,
        agent,
        "get_request",
        json!({"request_id":listed["items"][0]["id"]}),
    )
    .await;
    assert_eq!(read["proposals"][0]["rationale"], "Improve the guide");
}

async fn assert_mcp_rule_proposals(server: &Server, person: &Value, agent: &Value, task: &Value) {
    let target = person_requests::seed(server, person, "RuleTarget").await;
    let opened = call(
        server,
        agent,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "change",
            "target_entry_id": target["id"],
            "version": 1,
            "rule": true,
            "rationale": "Promote to rule"
        }),
    )
    .await;
    let say = opened["say"].as_str().unwrap();
    assert!(
        say.contains("can't be approved here") && !say.contains("http") && !say.contains("/r/")
    );
    let first_id = opened["proposal_ids"][0].clone();
    let first_proposal = opened["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == first_id)
        .unwrap();
    assert_eq!(first_proposal["rule_change"], true);
    assert_eq!(first_proposal["new_rule"], true);
    let old_hash = first_proposal["hash"].as_str().unwrap();

    let revised = call(
        server,
        agent,
        "revise_request",
        json!({
            "request_id": opened["id"],
            "proposal_id": first_id,
            "rule": false
        }),
    )
    .await;
    let revised_proposal = revised["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == first_id)
        .unwrap();
    assert_eq!(revised_proposal["rule_change"], true);
    assert_eq!(revised_proposal["new_rule"], false);
    assert_ne!(revised_proposal["hash"], old_hash);
    assert_rule_words(server, agent, &revised).await;

    assert_mcp_rule_limit_and_refusals(
        server,
        person,
        agent,
        task,
        (&opened, target["key"].as_str().unwrap()),
    )
    .await;
}

async fn assert_rule_words(server: &Server, agent: &Value, revised: &Value) {
    let arguments = json!({"request_id":revised["id"]});
    let read = call(server, agent, "get_request", arguments).await;
    for answer in [revised, &read] {
        let say = answer["say"].as_str().unwrap();
        assert!(
            say.contains("Rule changes can't be approved here yet"),
            "{say}"
        );
    }
}

async fn assert_mcp_rule_limit_and_refusals(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    (opened, target_key): (&Value, &str),
) {
    let rule_path = format!("{}/{}/rule", knowledge_path(), target_key);
    knowledge_body(
        request(
            server,
            person,
            Method::POST,
            &rule_path,
            json!({"version":1,"rule":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let big = create_knowledge(server, person, "BigEntry", "Big", &"x".repeat(9_995)).await;
    let over = call_error(
        server,
        agent,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "change",
            "target_entry_id": big["id"],
            "version": 1,
            "rule": true,
            "rationale": "Exceed limit"
        }),
    )
    .await;
    assert_eq!(over["code"], "knowledge.rules_limit_reached");

    for (tool, args) in [
        (
            "propose_knowledge",
            json!({"task_id":task["task_id"],"action":"create","path":"RuleCreate","summary":"S","content":"C","rule":true,"rationale":"Bad"}),
        ),
        (
            "propose_knowledge",
            json!({"task_id":task["task_id"],"action":"delete","target_path":"RuleTarget","version":2,"rule":true,"rationale":"Bad"}),
        ),
        (
            "revise_request",
            json!({"request_id":opened["id"],"proposal_id":opened["proposals"][0]["id"],"rule":true}),
        ),
    ] {
        let error = call_error(server, agent, tool, args).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "rule");
    }
}

async fn assert_mcp_rationale_and_name(server: &Server, agent: &Value, task: &Value) {
    let mut unknown = request_body("tools/call", NEWEST_VERSION);
    unknown["params"]["name"] = json!("create_request");
    unknown["params"]["arguments"] = json!({"task_id":task["task_id"],"action":"create","path":"Old tool","summary":"Summary","content":"Body"});
    assert_eq!(
        raw(server, agent, "tools/call", unknown.to_string())
            .await
            .json::<Value>()
            .await
            .unwrap()["error"]["code"],
        -32602
    );
    for rationale in [
        None,
        Some(json!(" ")),
        Some(json!("two\nlines")),
        Some(json!("\u{754c}".repeat(201))),
    ] {
        let mut arguments = person_requests::creation("Refused rationale");
        arguments["task_id"] = task["task_id"].clone();
        if let Some(value) = rationale {
            arguments["rationale"] = value;
        }
        let error = call_error(server, agent, "propose_knowledge", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "rationale");
    }
}

#[tokio::test]
async fn ask_without_to_reaches_agents_person() {
    let (server, _, agent) = tasks::setup().await;
    let spaces = call(&server, &agent, "list_spaces", json!({})).await;
    let sponsor_id = &spaces["items"][0]["caller_person_id"];
    let question = call(
        &server,
        &agent,
        "ask_question",
        json!({"question": "Which option?"}),
    )
    .await;
    assert_eq!(&question["waits_on"]["id"], sponsor_id);
    assert_eq!(question["waits_on"]["name"], "alice");
    let approval = call(
        &server,
        &agent,
        "ask_approval",
        json!({"action": "Publish draft"}),
    )
    .await;
    assert_eq!(&approval["waits_on"]["id"], sponsor_id);
    assert!(approval["say"].as_str().unwrap().contains("alice"));
    server.stop().await;
}

#[tokio::test]
async fn ask_to_viewer_names_eligible_people() {
    let (server, person, agent) = tasks::setup().await;
    login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let bob_id = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["username"] == "bob")
        .unwrap()["id"];
    let alice_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let error = call_error(
        &server,
        &agent,
        "ask_question",
        json!({"to": bob_id, "question": "Proceed?"}),
    )
    .await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "to");
    let detail = error["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains(&format!("alice ({alice_id})")) && !detail.contains("bob"),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_without_space_id_uses_proposal_space() {
    let (server, person, agent) = tasks::setup().await;
    let other = create_space(&server, &person, "Ops").await;
    join_agent_in_space(
        &server,
        &person,
        &agent,
        other["slug"].as_str().unwrap(),
        "Research agent",
    )
    .await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    join_agent_in_space(&server, &bob, &bob_agent, SPACE, "Bob agent").await;
    let bob_task = tasks::create(&server, &bob_agent, SPACE, "Propose note").await;
    let mut args = person_requests::creation("Shared note");
    args["task_id"] = bob_task["task_id"].clone();
    args["rationale"] = json!("Share note");
    let proposed = call(&server, &bob_agent, "propose_knowledge", args).await;
    let approved = call(
        &server,
        &agent,
        "approve_knowledge",
        json!({
            "proposal_id": proposed["proposals"][0]["id"],
            "hash": proposed["proposals"][0]["hash"],
            "quote": "Approved."
        }),
    )
    .await;
    assert_eq!(approved["state"], "resolved");
    server.stop().await;
}

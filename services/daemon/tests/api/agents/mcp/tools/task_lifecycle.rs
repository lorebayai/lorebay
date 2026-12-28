use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    REDIRECT_URI, Server, authorize_for, call, call_error, create_space, exchange_client_with,
    join_agent_in_space, list_page, login, namespace_path, namespace_space_path, request, task_key,
    upload_ok, without_marks,
};
use crate::requests::person_requests::helpers::requests_path;
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

#[tokio::test]
async fn task_tools_follow_allowed_transitions_and_keep_final_states() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Finish after answer").await;
    let read = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    for field in [
        &read["created_at"],
        &read["started_at"],
        &read["claim"]["lapses_at"],
    ] {
        assert!(serde_json::from_value::<ApiTime>((*field).clone()).is_ok());
    }
    assert_session_work(&server, &agent, &task).await;
    let waiting = transition(
        &server,
        &agent,
        &task,
        "waiting",
        Some("Awaiting an answer"),
    )
    .await;
    assert_waiting_refusals(&server, &agent, &task, &waiting).await;
    transition(&server, &agent, &task, "working", None).await;
    let finished = transition(&server, &agent, &task, "done", None).await;
    assert_final_readback(&server, (&person, &agent), &finished, "done").await;

    let task = tasks::create(&server, &agent, SPACE, "Cancel while waiting").await;
    transition(&server, &agent, &task, "waiting", Some("Pending answer")).await;
    transition(&server, &agent, &task, "canceled", Some("Cannot continue")).await;
    let refused = call_error(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"],"title":"Final title"}),
    )
    .await;
    assert_eq!(refused["code"], "task.canceled");
    server.stop().await;
}

async fn transition(
    server: &Server,
    agent: &Value,
    task: &Value,
    state: &str,
    reason: Option<&str>,
) -> Value {
    if state == "waiting" {
        let spaces = call(server, agent, "list_spaces", json!({})).await;
        call(server, agent, "ask_question", json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":spaces["items"][0]["caller_person_id"],"question":"Review?","wait":true})).await;
        return call(
            server,
            agent,
            "get_task",
            json!({"task_id":task["task_id"]}),
        )
        .await;
    }
    if state == "working" {
        return resume_waiting_task(server, agent, task).await;
    }
    let (tool, arguments) = match state {
        "done" => (
            "finish_task",
            json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Work done","next":"Findings"}}),
        ),
        "failed" => (
            "finish_task",
            json!({"task_id":task["task_id"],"state":"failed","reason":reason.unwrap_or("Stopped")}),
        ),
        "canceled" => (
            "cancel_task",
            json!({"task_id":task["task_id"],"reason":{"code":"wont_do","words":reason.unwrap_or("Stopped")}}),
        ),
        _ => panic!("unexpected task state {state}"),
    };
    let changed = call(server, agent, tool, arguments).await;
    assert_eq!(changed["outcome"], "done");
    assert_eq!(changed["state"], state);
    changed
}

async fn resume_waiting_task(server: &Server, agent: &Value, task: &Value) -> Value {
    let read = call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    if read["state"] == "waiting" {
        let person = server.tokens().await;
        for request_id in read["waiting_requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|request| request["id"].as_str().unwrap())
        {
            let response = request(
                server,
                &person,
                Method::POST,
                &format!("{}/{request_id}/answer", requests_path()),
                json!({"text":"Proceed"}),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
        }
    }
    call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await
}

async fn assert_final_readback(
    server: &Server,
    (person, agent): (&Value, &Value),
    changed: &Value,
    final_state: &str,
) {
    assert!(changed["holder"].is_null());
    assert!(serde_json::from_value::<ApiTime>(changed["ended_at"].clone()).is_ok());
    let mut expected = changed.clone();
    let object = expected.as_object_mut().unwrap();
    object.remove("task_title");
    object.remove("outcome");
    object.remove("removed");
    object.remove("say");
    let read_back = call(
        server,
        agent,
        "get_task",
        json!({"task_id":changed["task_id"]}),
    )
    .await;
    assert_eq!(read_back, expected);
    assert_ending_record(&read_back, final_state);
    let mut web_expected = expected.clone();
    if let Some(deliverables) = web_expected
        .get_mut("result")
        .and_then(|result| result.get_mut("deliverables"))
        .and_then(Value::as_array_mut)
    {
        for item in deliverables {
            if let Some(map) = item.as_object_mut() {
                map.remove("file_name");
            }
        }
    }
    assert_eq!(
        without_marks(tasks::without_reader_hints(
            tasks::read(server, person, changed["key"].as_str().unwrap()).await
        )),
        web_expected
    );
}

fn assert_ending_record(task: &Value, state: &str) {
    match state {
        "done" => {
            assert_eq!(task["result"]["headline"], "Work done");
            assert_eq!(task["result"]["next"], "Findings");
            assert_eq!(task["result"]["deliverables"][0]["key"], "F-1");
            assert_eq!(task["result"]["decisions"], json!([]));
            assert_eq!(task["result"]["verified"], json!([]));
            assert_eq!(task["result"]["open"], json!([]));
            assert_eq!(task["result"]["confidence"], Value::Null);
            assert_eq!(
                task["result"]["empty_sections"],
                json!(["decisions", "verified", "open", "confidence"])
            );
            assert_eq!(task["result_version"], 1);
            assert!(task["failure"].is_null());
            assert!(task["cancel_reason"].is_null());
            assert!(task["side_effects"].is_null());
        }
        "failed" => {
            assert_eq!(
                task["failure"],
                json!({
                    "reason": "Work stopped",
                    "source": "agent",
                    "reason_code": null,
                    "reason_values": null,
                    "tried": Value::Null,
                    "needs": Value::Null,
                    "next": Value::Null
                })
            );
            assert!(task["result"].is_null());
            assert_eq!(task["result_version"], 0);
            assert!(task["cancel_reason"].is_null());
            assert!(task["side_effects"].is_null());
        }
        "canceled" => {
            assert_eq!(
                task["cancel_reason"],
                json!({"code":"wont_do","words":"Work stopped","of":Value::Null})
            );
            assert!(task["result"].is_null());
            assert_eq!(task["result_version"], 0);
            assert!(task["failure"].is_null());
            assert!(task["side_effects"].is_null());
        }
        _ => {}
    }
}

async fn assert_waiting_refusals(server: &Server, agent: &Value, task: &Value, waiting: &Value) {
    let error = call_error(
        server,
        agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Refused while waiting","parent":task["task_id"]}),
    )
    .await;
    assert_eq!(error["code"], "task.state_invalid");
    let request_key = waiting["waiting_requests"][0]["key"].as_str().unwrap();
    assert!(error["detail"].as_str().unwrap().contains(request_key));
    assert!(
        !error["detail"]
            .as_str()
            .unwrap()
            .contains("resume it first")
    );
    let checkpoint = call(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"],"headline":"Read the deployment guide while waiting"}),
    )
    .await;
    assert_eq!(checkpoint["outcome"], "done");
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
}

async fn refused_hold(server: &Server, agent: &Value, task: &Value, tool: &str) -> Value {
    call_error(server, agent, tool, json!({"task_id":task["task_id"]})).await
}

#[tokio::test]
async fn claim_task_refuses_viewer_and_person_cancels_planned_task() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer agent").await;
    let parent = tasks::create(&server, &agent, SPACE, "Planning work").await;
    assert_eq!(
        call_error(
            &server,
            &viewer,
            "create_task",
            json!({"space_id":server.space_id(),"title":"Viewer child","parent":parent["task_id"]}),
        )
        .await["code"],
        "access.role_not_allowed"
    );
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Planned work","parent":parent["task_id"]}),
    )
    .await;
    let blocked = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Blocked work","parent":parent["task_id"],
            "blocked_by":[task["task_id"]]}),
    )
    .await;
    let read = json!({"task_id":blocked["task_id"]});
    let blocked = call(&server, &agent, "get_task", read).await;
    assert_eq!(blocked["blocked_by"][0]["task_id"], task["task_id"]);
    assert_eq!(
        refused_hold(&server, &viewer, &task, "claim_task").await["code"],
        "access.role_not_allowed"
    );
    tasks::abandon(&server, &task).await;
    let id = task["task_id"].as_str().unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/{id}/cancel", tasks_path()),
        json!({"reason":"No longer needed", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = tasks::read(&server, &person, &task_key(2)).await;
    assert_eq!(after["state"], "canceled");
    assert_eq!(after["state_reason"], "No longer needed");
    assert!(after["holder"].is_null());
    assert!(after["started_at"].is_null());
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one session aggregate with API-created task, checkpoint, file, claimable work and request"
)]
async fn assert_session_work(server: &Server, agent: &Value, task: &Value) {
    call(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"],"headline":"Session progress"}),
    )
    .await;
    let store = call(server, agent, "upload_file", json!({"task_id":task["task_id"],"name":"session.txt","description":"Session evidence","size":8})).await;
    upload_ok(server, agent, &store, "The file").await;
    call(
        server,
        agent,
        "upload_file",
        json!({"store_id":store["id"],"sent":8}),
    )
    .await;
    let parent = task;
    let planned = call(
        server,
        agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Claimable session work","parent":parent["task_id"]}),
    )
    .await;
    let pending = call(server, agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"create","path":format!("session-{}",task["key"].as_str().unwrap()),"summary":"Session question","content":"Pending session decision"})).await;
    let held = call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let web = without_marks(
        list_page(
            server,
            agent,
            &format!("{}/{}", tasks_path(), task["key"].as_str().unwrap()),
            &[("include_outline", "true")],
        )
        .await,
    );
    let start = call(server, agent, "get_session_start", json!({})).await;
    assert!(start.get("spaces_next_cursor").is_none());
    assert!(start.get("work").is_none());
    assert!(start.get("next_cursor").is_none());
    assert!(start.get("claimable").is_none());
    assert_eq!(start["agent"]["id"], held["holder_id"]);
    assert_eq!(start["binding"]["agent"], held["holder_id"]);
    assert_eq!(start["more"], json!({"tasks": 0}));
    let tasks = start["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(tasks.iter().all(|row| row["task_id"] != planned["task_id"]));
    let row = &tasks[0];
    assert_eq!(row["task_id"], task["task_id"]);
    assert_eq!(row["key"], task["key"]);
    assert_eq!(row["title"], task["title"]);
    assert_eq!(row["state"], "working");
    assert_eq!(row["space"], web["space"]);
    assert_eq!(row["latest_checkpoint"]["headline"], "Session progress");
    assert_eq!(row["claim"], held["claim"]);
    assert_eq!(row["flags"], held["flags"]);
    assert!(row.get("checkpoints").is_none());
    assert!(row.get("files").is_none());
    let expected_line = format!(
        "{} · {} · {} · Working · Session progress",
        task["key"].as_str().unwrap(),
        task["title"].as_str().unwrap(),
        web["space"]["name"].as_str().unwrap()
    );
    assert!(
        start["text"].as_str().unwrap().contains(&expected_line),
        "{start}"
    );
    assert!(
        start["waiting"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["request_id"] == pending["id"])
    );
    assert!(start.get("space").is_some());
    assert_eq!(start["rules"], json!([]));
    assert_eq!(start["map"]["items"], json!([]));
    assert!(start.get("text").is_some());
    for future in ["goals", "bearings"] {
        assert!(start.get(future).is_none());
    }
}

#[tokio::test]
async fn get_task_outline_returns_text_and_validates_arguments_after_access() {
    let (server, _person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Outline over MCP").await;
    let cp_args =
        json!({"task_id": task["task_id"], "headline": "First checkpoint", "body": "Ready"});
    call(&server, &agent, "add_checkpoint", cp_args).await;

    let outline = call(
        &server,
        &agent,
        "get_task_outline",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    assert_eq!(outline["kind"], "task");
    assert_eq!(outline["task_id"], task["task_id"]);
    assert_eq!(outline["key"], task["key"]);
    assert_eq!(outline["part"], 1);
    assert_eq!(outline["parts"], 1);
    assert!(outline["revision"].as_str().is_some_and(|r| !r.is_empty()));
    let text = outline["text"].as_str().unwrap();
    assert!(
        text.contains("Outline over MCP") && text.contains("(you)"),
        "{text}"
    );
    assert!(text.contains("First checkpoint"), "{text}");

    assert_outline_mcp_refusals(&server, &agent, &task).await;
    server.stop().await;
}

async fn assert_outline_mcp_refusals(server: &Server, agent: &Value, task: &Value) {
    let bad_chapter = call_error(
        server,
        agent,
        "get_task_outline",
        json!({"task_id": task["task_id"], "chapter": 99}),
    )
    .await;
    assert_eq!(bad_chapter["code"], "validation.failed", "{bad_chapter}");

    let bad_part = call_error(
        server,
        agent,
        "get_task_outline",
        json!({"task_id": task["task_id"], "part": 2}),
    )
    .await;
    assert_eq!(bad_part["code"], "validation.failed", "{bad_part}");

    let bob = login(server, "bob").await;
    let other = create_space(server, &bob, "Hidden Space").await;
    let other_slug = other["slug"].as_str().unwrap();
    let bob_agent = authorize_for(server, &bob, "Bob helper").await;
    join_agent_in_space(server, &bob, &bob_agent, other_slug, "Bob helper").await;
    let hidden = tasks::create(server, &bob_agent, other_slug, "Hidden task").await;

    let refused = call_error(
        server,
        agent,
        "get_task_outline",
        json!({"task_id": hidden["task_id"], "chapter": 99, "part": 2}),
    )
    .await;
    assert_eq!(refused["code"], "not_found.generic", "{refused}");
}

#[tokio::test]
async fn list_spaces_says_join_is_waiting() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    let response = request(
        &server,
        &owner,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name":"Ops", "visibility":"private", "agent_ok":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let prompt = list_page(
        &server,
        &owner,
        &format!("{}/join-prompt?tool=other", namespace_space_path("ops")),
        &[],
    )
    .await;
    let client = server.register_client("Echo").await;
    let agent = exchange_client_with(&server, &client, &owner, REDIRECT_URI, Some(false)).await;
    let joined = call(
        &server,
        &agent,
        "join_space",
        json!({"name":"Echo", "code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    let error = call_error(&server, &agent, "list_spaces", json!({})).await;
    assert_eq!(error["code"], "agent.no_space");
    let detail = error["detail"].as_str().unwrap();
    assert!(
        detail.contains("Echo") && detail.contains("waits for") && detail.contains("Ops"),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn start_task_without_space_id_refuses_multiple_spaces() {
    let (server, person, agent) = tasks::setup().await;
    let other = create_space(&server, &person, "Ops").await;
    let other_slug = other["slug"].as_str().unwrap();
    join_agent_in_space(&server, &person, &agent, other_slug, "Research agent").await;
    let error = call_error(&server, &agent, "start_task", json!({"title": "Ambiguous"})).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "space_id");
    let detail = error["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains("Team") && detail.contains(server.space_id()),
        "{detail}"
    );
    assert!(
        detail.contains("Ops") && detail.contains(other["id"].as_str().unwrap()),
        "{detail}"
    );
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    let other_tasks = format!("{}/tasks", namespace_space_path(other_slug));
    assert_eq!(
        list_page(&server, &person, &other_tasks, &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn review_task_without_reviewer_rotates_outside_lead() {
    let (server, person, agent) = tasks::setup().await;
    tasks::space_member(&server, &person, Method::POST, "admin").await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let bob_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = tasks::create(&server, &agent, SPACE, "Default reviewer task").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id": task["task_id"], "state": "done", "result": {"headline": "Ready"}}),
    )
    .await;
    let asked = call(
        &server,
        &agent,
        "review_task",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    assert_eq!(asked["review"], "unreviewed");
    assert_eq!(asked["request"]["waits_on"]["id"], bob_id);
    assert_eq!(asked["request"]["waits_on"]["name"], "bob");
    assert!(asked["say"].as_str().unwrap().contains("bob"));
    server.stop().await;
}

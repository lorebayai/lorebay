use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, call, call_error, create_space,
    exchange_client_with, grant_org_admin, join_agent_in_space, list_page, login, namespace_path,
    namespace_space_path, request, task_key, two_people, upload_ok, without_marks,
};
use crate::requests::person_requests::helpers::{proposal_path, requests_path};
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

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "scenario covers validation, secret scrubbing, and listing across task lifecycle states"
)]
async fn ending_tools_require_one_line_reason_before_stopping() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Wait for a person").await;
    assert_ending_validation(&server, &agent, &task).await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/{}/finish", tasks_path(), task_key(1)),
        json!({"state":"done"}),
    )
    .await;
    assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["state"],
        "working"
    );
    let response = call_error(&server, &agent, "finish_task", json!({"task_id":task["task_id"],"state":"failed","reason":format!("{}password=secret12", "a".repeat(1973))})).await;
    assert_eq!(response["code"], "validation.failed");
    assert!(!response.to_string().contains("secret12"));
    assert_eq!(response["errors"][0]["field"], "reason");
    let changed = call(&server, &agent, "finish_task", json!({"task_id":task["task_id"],"state":"failed","reason":"password=secret12","tried":"password=secret12","result":{"headline":"Failed","next":format!("Bearer {}", "abcdefghijklmnop")}})).await;
    assert_eq!(
        changed["state_reason"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(
        changed["failure"],
        json!({
            "reason": "password=[secret removed by Lorebay]",
            "source": "agent",
            "reason_code": null,
            "reason_values": null,
            "tried": "password=[secret removed by Lorebay]",
            "needs": Value::Null,
            "next": Value::Null
        })
    );
    assert_eq!(
        changed["result"],
        json!({
            "headline":"Failed",
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"Bearer [secret removed by Lorebay]",
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    assert_eq!(
        changed["removed"],
        json!([
            "1 secret removed from T-1's result; rotate it.",
            "1 secret removed from T-1's failure reason; rotate it.",
            "1 secret removed from T-1's failure tried; rotate it."
        ])
    );
    let open = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(open["items"][0]["state"], "failed");
    server.stop().await;
}

#[tokio::test]
async fn claim_task_refuses_takeover_and_holder_completes_upload() {
    let (server, person, agent) = tasks::setup().await;
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    let task = tasks::create(&server, &agent, SPACE, "Held work").await;
    assert_non_holder_refusals(&server, &peer, &task).await;
    let file = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id":task["task_id"],"name":"report.txt","description":"Report","size":12}),
    )
    .await;
    transition(
        &server,
        &agent,
        &task,
        "waiting",
        Some("Awaiting an answer"),
    )
    .await;
    let held = refused_hold(&server, &peer, &task, "claim_task").await;
    assert_eq!(held["code"], "task.held");
    assert!(
        held["detail"]
            .as_str()
            .unwrap()
            .contains("Research agent since")
    );
    assert_non_holder_refusals(&server, &peer, &task).await;
    transition(&server, &agent, &task, "working", None).await;
    upload_ok(&server, &agent, &file, "Report bytes").await;
    let report = json!({"store_id":file["id"],"sent":12,"idempotency_key":uuid::Uuid::now_v7()});
    let complete = call(&server, &agent, "upload_file", report.clone()).await;
    assert_eq!(complete["size"], 12);
    assert_eq!(complete["state"], "draft");
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["files"][0]["key"],
        file["key"]
    );

    let before = tasks::read(&server, &person, &task_key(1)).await;
    let mut repeated = report.clone();
    repeated["idempotency_key"] = json!(uuid::Uuid::now_v7());
    assert_eq!(
        call(&server, &agent, "upload_file", repeated).await,
        complete
    );
    assert_eq!(tasks::read(&server, &person, &task_key(1)).await, before);
    transition(&server, &agent, &task, "done", None).await;
    let replayed = call(&server, &agent, "upload_file", report).await;
    assert_eq!(replayed["state"], "final");
    let mut final_file = complete;
    final_file["state"] = json!("final");
    assert_eq!(replayed, final_file);
    server.stop().await;
}

#[tokio::test]
async fn propose_knowledge_waits_until_approved_or_withdrawn() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    for (index, decision) in ["approve", "decline", "decline"].into_iter().enumerate() {
        let task = tasks::create(&server, &agent, SPACE, "Wait for Knowledge decision").await;
        let proposed = call(&server, &agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"create","path":format!("guide-{index}"),"summary":"Guide","content":"Guide body"})).await;
        let waiting = tasks::read(&server, &person, task["key"].as_str().unwrap()).await;
        assert_eq!(waiting["state"], "working");
        assert_attribution(&waiting, "alice", Some("Research agent"));
        assert!(waiting["state_reason"].is_null());
        assert_eq!(waiting["waiting_requests"], json!([]));
        if index == 0 {
            assert_waiting_request_appends(&server, &person, &agent, &task, &proposed).await;
        }
        if index == 2 {
            transition(&server, &agent, &task, "done", None).await;
        }
        let path = format!(
            "{}/{decision}",
            proposal_path(&server, proposed["proposal_ids"][0].as_str().unwrap()).await
        );
        let body = if decision == "decline" {
            json!({"text":"Withdrawn by sponsor","hash":proposed["proposals"][0]["hash"]})
        } else {
            json!({"hash":proposed["proposals"][0]["hash"]})
        };
        let decider = if index == 0 { &bob } else { &person };
        let response = request(&server, decider, Method::POST, &path, body).await;
        assert_eq!(response.status(), StatusCode::OK);
        let after = tasks::read(&server, &person, task["key"].as_str().unwrap()).await;
        assert_eq!(after["state"], if index == 2 { "done" } else { "working" });
        if index == 0 {
            assert_agent_waiting_requests(&server, (&person, &bob), &proposed, true).await;
        }
        assert_attribution(&after, "alice", Some("Research agent"));
        assert!(after["state_changed_at"].as_str() >= waiting["state_changed_at"].as_str());
        assert!(after["state_reason"].is_null());
    }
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
        without_marks(tasks::without_next_chat_hint(
            tasks::read(server, person, changed["key"].as_str().unwrap()).await
        )),
        web_expected
    );
}

async fn assert_ending_validation(server: &Server, agent: &Value, task: &Value) {
    for (tool, body, field) in [
        ("finish_task", json!({"state":"failed"}), "reason"),
        (
            "finish_task",
            json!({"state":"failed","reason":{"code":"wont_do","words":"Stop"}}),
            "reason",
        ),
        (
            "finish_task",
            json!({"state":"failed","reason":"Stop","review":true}),
            "review",
        ),
        (
            "finish_task",
            json!({"state":"done","result":{"headline":"Done"},"tried":"Checked"}),
            "tried",
        ),
        (
            "finish_task",
            json!({"state":"done","result":{"headline":"Done"},"review":false,"reviewer":"00000000-0000-0000-0000-000000000000"}),
            "review",
        ),
        ("finish_task", json!({"state":"done"}), "result.headline"),
        ("cancel_task", json!({}), "reason"),
        ("cancel_task", json!({"reason":"Plain string"}), "reason"),
        (
            "cancel_task",
            json!({"reason":{"code":"bad","words":"Stop"}}),
            "reason.code",
        ),
        (
            "cancel_task",
            json!({"reason":{"code":"duplicate","words":"Duplicate"}}),
            "reason.of",
        ),
        (
            "cancel_task",
            json!({"reason":{"code":"duplicate","words":"Duplicate","of":"T-1"}}),
            "reason.of",
        ),
    ] {
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(server, agent, tool, arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
    }
    assert_non_duplicate_of_rejected(server, agent, task).await;
    assert_one_line_reasons(server, agent, task).await;
}

async fn assert_one_line_reasons(server: &Server, agent: &Value, task: &Value) {
    for bad_reason in ["", "  ", "First\0Second", "First\nSecond", "First\rSecond"] {
        for (tool, body) in [
            (
                "finish_task",
                json!({"task_id":task["task_id"],"state":"failed","reason":bad_reason}),
            ),
            (
                "cancel_task",
                json!({"task_id":task["task_id"],"reason":{"code":"wont_do","words":bad_reason}}),
            ),
        ] {
            assert_eq!(
                call_error(server, agent, tool, body).await["code"],
                "validation.failed"
            );
        }
    }
}

async fn assert_non_duplicate_of_rejected(server: &Server, agent: &Value, task: &Value) {
    for of in ["T-1", "", "  "] {
        let body = json!({
            "task_id": task["task_id"],
            "reason": {"code": "stopped", "words": "Stopped", "of": of}
        });
        let error = call_error(server, agent, "cancel_task", body).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "reason.of");
        assert_eq!(
            error["errors"][0]["detail"],
            "Send reason.of only when code is duplicate."
        );
    }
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

async fn assert_non_holder_refusals(server: &Server, peer: &Value, task: &Value) {
    for (tool, extra) in [
        ("add_checkpoint", json!({"headline":"Wrong writer"})),
        (
            "upload_file",
            json!({"name":"wrong.txt","description":"Wrong writer","size":0}),
        ),
        ("change_task", json!({"result":{"headline":"Wrong writer"}})),
    ] {
        let mut arguments = extra;
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(server, peer, tool, arguments).await;
        assert_eq!(error["code"], "task.not_holder");
        assert!(error["detail"].as_str().unwrap().contains("Research agent"));
        assert!(
            error["detail"]
                .as_str()
                .unwrap()
                .contains("Tell your person. To help, start a task of your own for your part.")
        );
    }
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

fn assert_attribution(task: &Value, person: &str, agent: Option<&str>) {
    assert_eq!(task["state_changed_by"], person);
    assert_eq!(task["state_changed_agent_name"], json!(agent));
    assert!(serde_json::from_value::<ApiTime>(task["state_changed_at"].clone()).is_ok());
}

async fn assert_waiting_request_appends(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    original: &Value,
) {
    let appended = call(
        server,
        agent,
        "propose_knowledge",
        json!({"rationale":"Improve the guide",
            "task_id":task["task_id"],"action":"create","path":"duplicate-wait",
            "summary":"Guide","content":"Guide body"
        }),
    )
    .await;
    assert_eq!(appended["id"], original["id"]);
    assert_eq!(appended["waits_on"], original["waits_on"]);
    assert_eq!(appended["proposals"].as_array().unwrap().len(), 2);
    assert_ne!(appended["proposal_ids"], original["proposal_ids"]);
    assert_eq!(
        tasks::read(server, person, task["key"].as_str().unwrap()).await["state"],
        "working"
    );
    let child = appended["proposal_ids"][0].as_str().unwrap();
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{}/decline", proposal_path(server, child).await),
        json!({"hash":appended["proposals"].as_array().unwrap().iter().find(|p| p["id"] == child).unwrap()["hash"],"text":"Only the first proposal is needed"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap()["status"], "pending");
    assert_eq!(
        tasks::read(server, person, task["key"].as_str().unwrap()).await["state"],
        "working"
    );
    let requests = list_page(server, person, &requests_path(), &[]).await;
    assert_eq!(requests["items"].as_array().unwrap().len(), 1);
    assert_agent_waiting_requests(server, (person, person), original, false).await;
}

async fn assert_agent_waiting_requests(
    server: &Server,
    (sponsor, nonmember_admin): (&Value, &Value),
    proposal: &Value,
    resolved: bool,
) {
    let detail_resp = request(
        server,
        sponsor,
        Method::GET,
        &namespace_path("/agents/Research agent"),
        Value::Null,
    )
    .await;
    assert_eq!(detail_resp.status(), StatusCode::OK);
    let detail: Value = detail_resp.json().await.unwrap();
    if resolved {
        assert_eq!(detail["waiting"], json!([]));
        nonmember_admin_waiting(server, sponsor, nonmember_admin).await;
    } else {
        assert_eq!(
            detail["waiting"],
            json!([{
                "id": proposal["id"],
                "key": proposal["key"],
                "kind": "proposal",
                "short_link": proposal["short_link"],
            }])
        );
        assert!(proposal["short_link"].is_string());
    }
}

async fn nonmember_admin_waiting(server: &Server, alice: &Value, bob: &Value) {
    grant_org_admin(server, bob, "bob").await;
    let alice_only = create_space(server, alice, "Alice Only Space").await;
    let alice_slug = alice_only["slug"].as_str().unwrap();
    let agent = authorize_for(server, alice, "Research agent").await;
    join_agent_in_space(server, alice, &agent, alice_slug, "Research agent").await;
    let task = tasks::create(server, &agent, alice_slug, "Hidden wait").await;
    let hidden_req = call(
        server,
        &agent,
        "propose_knowledge",
        json!({"rationale":"Improve the guide",
            "task_id": task["task_id"],
            "action": "create",
            "path": "hidden-guide",
            "summary": "Hidden",
            "content": "Hidden body"
        }),
    )
    .await;
    let alice_detail: Value = request(
        server,
        alice,
        Method::GET,
        &namespace_path("/agents/Research agent"),
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    assert!(
        alice_detail["waiting"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == hidden_req["id"])
    );
    let bob_detail = request(
        server,
        bob,
        Method::GET,
        &namespace_path("/agents/Research%20agent?sponsor=alice"),
        Value::Null,
    )
    .await;
    assert_eq!(bob_detail.status(), StatusCode::OK);
    let bob_json: Value = bob_detail.json().await.unwrap();
    assert_eq!(bob_json["waiting"], json!([]));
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
async fn verify_task_over_mcp_enforces_independence_and_refusals() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "MCP verify task").await;
    let cp_id = finish_mcp_verified_task(&server, &agent, &task).await;

    let same_party_peer = authorize_for(&server, &person, "Peer agent").await;
    join_agent_in_space(
        &server,
        &person,
        &same_party_peer,
        server.space_id(),
        "Peer agent",
    )
    .await;
    assert_mcp_structured_readback(&server, &same_party_peer, &task, &cp_id).await;
    let claimed = call(
        &server,
        &same_party_peer,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": true,
            "evidence": "https://ci.example.com/2"
        }),
    )
    .await;
    assert_eq!(claimed["outcome"], "done");
    assert_eq!(claimed["item"]["state"], "claimed_pass");
    assert_eq!(claimed["verified_count"], "0 of 1 checked");

    let bob = login(&server, "bob").await;
    let scout = authorize_for(&server, &bob, "Scout").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    join_agent_in_space(&server, &bob, &scout, server.space_id(), "Scout").await;
    assert_mcp_verify_viewer_and_refusals(&server, &person, &scout, &task).await;
    assert_mcp_verify_failure_and_idempotency(&server, &scout, &task).await;
    server.stop().await;
}

async fn draft_mcp_verified_task(server: &Server, agent: &Value, task: &Value) {
    let working_verified = call(
        server,
        agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Draft",
                "verified": [{"what": "Tests", "outcome": "pass"}],
                "confidence": {"level": "medium", "reason": "Draft checks passed"}
            }
        }),
    )
    .await;
    assert_eq!(working_verified["result_version"], 0);
    assert_eq!(
        working_verified["result"]["verified"][0]["state"],
        "claimed_pass"
    );
    assert_eq!(
        working_verified["result"]["confidence"],
        json!({"level": "medium", "reason": "Draft checks passed"})
    );
}

async fn finish_mcp_verified_task(server: &Server, agent: &Value, task: &Value) -> String {
    let checkpoint = call(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id": task["task_id"], "headline": "Prepared verified run"}),
    )
    .await;
    let cp_id = checkpoint["checkpoint"]["id"].as_str().unwrap().to_owned();
    draft_mcp_verified_task(server, agent, task).await;

    let finished = call(
        server,
        agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Done",
                "decisions": [{
                    "choice": "Ship MCP schema",
                    "reason": "Structured handoffs",
                    "alternatives_ruled_out": "Free text",
                    "dead_ends": "Inline tags"
                }],
                "verified": [{"what": "Unit tests", "outcome": "not_run", "evidence": "https://ci.example.com/1"}],
                "open": [
                    {"kind": "note", "text": "Monitor logs"},
                    {"kind": "watch_for", "text": "Queue depth", "if_happens": "Scale workers"}
                ],
                "next": "Run post-deploy check",
                "confidence": {"level": "medium", "reason": "Pending independent check"}
            }
        }),
    )
    .await;
    assert_eq!(finished["result"]["verified_count"], "0 of 1 checked");
    assert_eq!(finished["result"]["verified"][0]["key"], "V-1");
    assert_eq!(finished["result"]["verified"][0]["state"], "not_run");
    cp_id
}

async fn assert_mcp_structured_readback(server: &Server, peer: &Value, task: &Value, cp_id: &str) {
    let mut expected = json!({
        "headline": "Done",
        "deliverables": [],
        "decisions": [{
            "choice": "Ship MCP schema",
            "reason": "Structured handoffs",
            "alternatives_ruled_out": "Free text",
            "dead_ends": "Inline tags",
            "checkpoint": cp_id
        }],
        "verified": [{
            "key": "V-1",
            "what": "Unit tests",
            "outcome": "not_run",
            "evidence": "https://ci.example.com/1",
            "checkpoint": cp_id,
            "state": "not_run",
            "state_line": "not run",
            "outcomes": []
        }],
        "verified_count": "0 of 1 checked",
        "open": [
            {"kind": "note", "text": "Monitor logs", "if_happens": null, "checkpoint": cp_id, "passage": null},
            {"kind": "watch_for", "text": "Queue depth", "if_happens": "Scale workers", "checkpoint": cp_id, "passage": null}
        ],
        "next": "Run post-deploy check",
        "confidence": {"level": "medium", "reason": "Pending independent check"},
        "empty_sections": ["deliverables"]
    });
    let read = call(
        server,
        peer,
        "get_task",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    let item_id = read["result"]["verified"][0]["id"].clone();
    assert!(
        item_id
            .as_str()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .is_some(),
        "{read}"
    );
    expected["verified"][0]["id"] = item_id;
    assert_eq!(read["result"], expected);
    let history = call(
        server,
        peer,
        "get_task",
        json!({"task_id": task["task_id"], "include_results": true}),
    )
    .await;
    assert_eq!(history["results"]["items"][0]["version"], 1);
    assert_eq!(history["results"]["items"][0]["result"], expected);
}

async fn assert_mcp_verify_viewer_and_refusals(
    server: &Server,
    person: &Value,
    scout: &Value,
    task: &Value,
) {
    let viewer_err = call_error(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": true,
            "evidence": "https://ci.example.com/3"
        }),
    )
    .await;
    assert_eq!(viewer_err["code"], "access.role_not_allowed");

    tasks::space_member(server, person, Method::PATCH, "contributor").await;
    let stale = call_error(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": true,
            "evidence": "https://ci.example.com/5",
            "version": 2
        }),
    )
    .await;
    assert_eq!(stale["code"], "task.result_changed");
    assert!(
        stale["detail"]
            .as_str()
            .unwrap()
            .contains("is at v1; the answer was for v2")
    );

    let unknown = call_error(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-99",
            "pass": true,
            "evidence": "https://ci.example.com/5"
        }),
    )
    .await;
    assert_eq!(unknown["code"], "not_found.generic");
}

async fn assert_mcp_verify_failure_and_idempotency(server: &Server, scout: &Value, task: &Value) {
    let failed = call(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": false,
            "evidence": "https://ci.example.com/4"
        }),
    )
    .await;
    assert_eq!(failed["item"]["state"], "failed");

    let key = "019b0200-0000-7000-8000-000000000077";
    let first = call(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": true,
            "evidence": "https://ci.example.com/5",
            "idempotency_key": key
        }),
    )
    .await;
    let repeat = call(
        server,
        scout,
        "verify_task",
        json!({
            "task_id": task["task_id"],
            "item": "V-1",
            "pass": true,
            "evidence": "https://ci.example.com/5",
            "idempotency_key": key
        }),
    )
    .await;
    assert_eq!(first["item"]["state"], "checked");
    assert_eq!(first["verified_count"], "1 of 1 checked");
    assert_eq!(first, repeat);
    assert_eq!(first["item"]["outcomes"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn review_task_over_mcp_opens_request_and_enforces_refusals() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    let scout = authorize_for(&server, &bob, "Scout").await;
    tasks::space_member(&server, &person, Method::POST, "admin").await;
    join_agent_in_space(&server, &bob, &scout, server.space_id(), "Scout").await;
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

    let reviewed = tasks::create(&server, &agent, SPACE, "MCP finish review").await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": reviewed["task_id"],
            "state": "done",
            "review": true,
            "result": {"headline": "Ready over MCP"}
        }),
    )
    .await;
    assert_eq!(finished["review"], "unreviewed");
    assert_eq!(finished["review_words"], "to review");
    let listed = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id": server.space_id(), "group": "to_review"}),
    )
    .await;
    assert!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["task_id"] == reviewed["task_id"])
    );
    let duplicate = call_error(
        &server,
        &agent,
        "review_task",
        json!({"task_id": reviewed["task_id"], "reviewer": bob_id}),
    )
    .await;
    assert_eq!(duplicate["code"], "task.review_open");

    assert_mcp_late_review_and_refusals(&server, &person, &agent, (&scout, &bob_id)).await;
    assert_mcp_solo_no_reviewer(&server, &person).await;
    server.stop().await;
}

async fn assert_mcp_late_review_and_refusals(
    server: &Server,
    person: &Value,
    agent: &Value,
    (scout, bob_id): (&Value, &str),
) {
    let delivered_task = tasks::create(server, agent, SPACE, "MCP late review").await;
    let delivered = call(
        server,
        agent,
        "finish_task",
        json!({
            "task_id": delivered_task["task_id"],
            "state": "done",
            "result": {"headline": "Delivered first"}
        }),
    )
    .await;
    assert_eq!(delivered["review"], "unreviewed");
    assert_eq!(delivered["review_words"], "Delivered to alice");
    assert!(
        delivered["say"]
            .as_str()
            .unwrap()
            .contains("is delivered to alice; no one outside alice's party will review it.")
    );
    let non_uuid = call_error(
        server,
        agent,
        "review_task",
        json!({"task_id": delivered_task["task_id"], "reviewer": "bob"}),
    )
    .await;
    assert_eq!(non_uuid["code"], "validation.failed");

    let key = "019b0200-0000-7000-8000-000000000088";
    let asked = call(
        server,
        agent,
        "review_task",
        json!({"task_id": delivered_task["task_id"], "reviewer": bob_id, "idempotency_key": key}),
    )
    .await;
    let repeat = call(
        server,
        agent,
        "review_task",
        json!({"task_id": delivered_task["task_id"], "reviewer": bob_id, "idempotency_key": key}),
    )
    .await;
    assert_eq!(asked["review"], "unreviewed");
    assert_eq!(asked["review_words"], "to review");
    assert_eq!(asked["request"]["waits_on"]["name"], "bob");
    assert!(asked["say"].is_string());
    assert_eq!(repeat["request"]["id"], asked["request"]["id"]);
    assert_eq!(repeat["review"], asked["review"]);
    assert_eq!(repeat["review_words"], asked["review_words"]);

    assert_mcp_review_role_and_state_refusals(server, person, agent, (scout, bob_id)).await;
}

async fn assert_mcp_review_role_and_state_refusals(
    server: &Server,
    person: &Value,
    agent: &Value,
    (scout, bob_id): (&Value, &str),
) {
    let working = tasks::create(server, agent, SPACE, "MCP still working").await;
    let state_err = call_error(
        server,
        agent,
        "review_task",
        json!({"task_id": working["task_id"], "reviewer": bob_id}),
    )
    .await;
    assert_eq!(state_err["code"], "task.state_invalid");

    let other_agent = call_error(
        server,
        scout,
        "review_task",
        json!({"task_id": working["task_id"], "reviewer": bob_id}),
    )
    .await;
    assert_eq!(other_agent["code"], "access.role_not_allowed");
    tasks::space_member(server, person, Method::PATCH, "viewer").await;
    let viewer = call_error(
        server,
        scout,
        "review_task",
        json!({"task_id": working["task_id"], "reviewer": bob_id}),
    )
    .await;
    assert_eq!(viewer["code"], "access.role_not_allowed");
}

async fn assert_mcp_solo_no_reviewer(server: &Server, person: &Value) {
    let solo = create_space(server, person, "MCP Solo").await;
    let solo_id = solo["id"].as_str().unwrap();
    let solo_slug = solo["slug"].as_str().unwrap();
    let solo_agent = authorize_for(server, person, "Solo agent").await;
    join_agent_in_space(server, person, &solo_agent, solo_id, "Solo agent").await;
    let task = tasks::create(server, &solo_agent, solo_slug, "MCP solo finish").await;
    let result = call(
        server,
        &solo_agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "review": true,
            "result": {"headline": "Solo result"}
        }),
    )
    .await;
    assert_eq!(result["review"], "unreviewed");
    assert_eq!(result["review_words"], "No reviewer yet");
    assert_eq!(
        result["review_reason"],
        "No reviewer besides alice · ask an owner or admin of MCP Solo"
    );
}

#[tokio::test]
async fn verdicts_and_next_attempt_over_mcp() {
    let (server, alice, alice_agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob MCP").await;
    assert_eq!(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/members", namespace_space_path(SPACE)),
            json!({"person": "bob", "role": "admin"}),
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    join_agent_in_space(&server, &bob, &bob_agent, server.space_id(), "Bob MCP").await;

    let (task_id, key) = setup_mcp_verdict_task(&server, &alice_agent).await;
    assert_mcp_person_only_and_returned(&server, (&bob, &alice_agent), (&task_id, &key)).await;
    assert_mcp_claim_and_v2_isolation(&server, &alice_agent, &bob_agent, &task_id).await;
    server.stop().await;
}

async fn setup_mcp_verdict_task(server: &Server, alice_agent: &Value) -> (String, String) {
    let created = tasks::create(server, alice_agent, SPACE, "MCP verdict task").await;
    let task_id = created["task_id"].as_str().unwrap().to_owned();
    let key = created["key"].as_str().unwrap().to_owned();
    call(
        server,
        alice_agent,
        "add_checkpoint",
        json!({"task_id": task_id, "headline": "Attempt 1 checkpoint"}),
    )
    .await;
    let first = store_verdict_file(server, alice_agent, &task_id, "Early notes").await;
    let pinned = store_verdict_file(server, alice_agent, &task_id, "Reviewed notes").await;
    assert_eq!(first["id"], pinned["id"]);
    assert_eq!(pinned["version"], 2);
    let finished = call(
        server,
        alice_agent,
        "finish_task",
        json!({
            "task_id": task_id,
            "state": "done",
            "review": true,
            "result": {
                "headline": "Attempt 1 done",
                "open": [{
                    "kind": "note", "text": "Check the reviewed notes",
                    "passage": {"file": pinned["id"], "version": 2,
                        "lines": {"start": 1, "end": 1}, "quote": "Reviewed notes"}
                }],
                "verified": [{"what": "MCP v1 item", "outcome": "pass", "evidence": "https://ci.example.com/mcp-v1"}]
            }
        }),
    )
    .await;
    assert_eq!(finished["result_version"], 1);
    (task_id, key)
}

async fn assert_mcp_person_only_and_returned(
    server: &Server,
    (bob, alice_agent): (&Value, &Value),
    (task_id, key): (&str, &str),
) {
    for (tool, args) in [
        ("accept_task", json!({"task_id": task_id, "version": 1})),
        (
            "return_task",
            json!({"task_id": task_id, "version": 1, "reason": "Agent blocked"}),
        ),
        (
            "decline_task",
            json!({"task_id": task_id, "version": 1, "reason": "not_needed"}),
        ),
    ] {
        let expected = if tool == "accept_task" {
            "request.relay_not_allowed"
        } else {
            "validation.failed"
        };
        let err = call_error(server, alice_agent, tool, args).await;
        assert_eq!(err["code"], expected);
    }
    let returned = request(
        server,
        bob,
        Method::POST,
        &format!("{}/{key}/return", tasks_path()),
        json!({"version": 1, "reason": "Fix over MCP", "tag": "has_errors"}),
    )
    .await;
    assert_eq!(returned.status(), StatusCode::OK);
    let listed = call(
        server,
        alice_agent,
        "list_tasks",
        json!({"space_id": server.space_id(), "group": "returned"}),
    )
    .await;
    let rows = listed["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["review"], "changes_requested");
    assert_eq!(rows[0]["review_words"], "returned");
    assert_eq!(rows[0]["review_reason"], "Fix over MCP");
}

async fn assert_mcp_claim_and_v2_isolation(
    server: &Server,
    alice_agent: &Value,
    bob_agent: &Value,
    task_id: &str,
) {
    let other_sponsor =
        call_error(server, bob_agent, "claim_task", json!({"task_id": task_id})).await;
    assert_eq!(other_sponsor["code"], "task.other_sponsor");
    let claimed = call(
        server,
        alice_agent,
        "claim_task",
        json!({"task_id": task_id}),
    )
    .await;
    assert_eq!(claimed["state"], "working");
    assert_eq!(claimed["attempt"], 2);
    assert_eq!(claimed["return_reason"], "Fix over MCP");
    assert_eq!(claimed["return_tag"], "has_errors");

    let draft = store_verdict_file(server, alice_agent, task_id, "Revised notes").await;
    assert_eq!(draft["version"], 3);
    assert_eq!(draft["state"], "draft");
    let history = call(
        server,
        alice_agent,
        "get_task_history",
        json!({"task_id": task_id}),
    )
    .await;
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    let results = call(
        server,
        alice_agent,
        "get_task",
        json!({"task_id": task_id, "include_results": true}),
    )
    .await;
    assert_eq!(results["results"]["items"].as_array().unwrap().len(), 1);
    let original = &results["results"]["items"][0]["result"];
    assert_eq!(original["deliverables"][0]["id"], draft["id"]);
    assert_eq!(original["deliverables"][0]["version"], 2);
    assert_eq!(original["deliverables"][0]["state"], "final");
    assert_eq!(original["open"][0]["passage"]["version"], 2);
    let v2 = call(
        server,
        alice_agent,
        "finish_task",
        json!({"task_id": task_id, "state": "done", "result": {"headline": "Attempt 2 finished"}}),
    )
    .await;
    assert_eq!(v2["result_version"], 2);
    assert_eq!(v2["attempt"], 2);
    assert_eq!(v2["result"]["verified"], json!([]));
    assert!(v2["result"].get("verified_count").is_none());
    assert_eq!(v2["result"]["deliverables"][0]["version"], 3);
}

async fn store_verdict_file(server: &Server, agent: &Value, task_id: &str, content: &str) -> Value {
    call(
        server,
        agent,
        "upload_file",
        json!({
            "task_id": task_id, "name": "review.txt", "description": "Review notes",
            "content": content, "encoding": "utf-8", "size": content.len()
        }),
    )
    .await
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
async fn claim_task_qualifies_other_persons_agent_with_same_name() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    create_space(&server, &alice, "Team").await;
    tasks::space_member(&server, &alice, Method::POST, "contributor").await;
    let alice_agent = authorize_for(&server, &alice, "Claude Code").await;
    let bob_agent = authorize_for(&server, &bob, "Claude Code").await;
    let task = tasks::create(&server, &alice_agent, SPACE, "Held work").await;
    let error = refused_hold(&server, &bob_agent, &task, "claim_task").await;
    let detail = error["detail"].as_str().unwrap();
    assert_eq!(error["code"], "task.held");
    assert!(
        detail.starts_with("T-1 is already claimed by alice's Claude Code since ")
            && detail.ends_with(
                " UTC. Tell your person. To help, start a task of your own for your part."
            ),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn start_task_without_space_id_uses_sole_space() {
    let (server, _, agent) = tasks::setup().await;
    let started = call(
        &server,
        &agent,
        "start_task",
        json!({"title": "In sole space"}),
    )
    .await;
    assert_eq!(started["space"]["id"], server.space_id());
    assert_eq!(started["task_title"], "In sole space");
    server.stop().await;
}

#[tokio::test]
async fn start_task_tells_viewer_agent_who_can_change_role() {
    let (server, owner, _) = tasks::setup().await;
    tasks::space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Viewer agent").await;
    tasks::space_member(&server, &owner, Method::PATCH, "viewer").await;
    let error = call_error(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":"View only"}),
    )
    .await;
    assert_eq!(error["code"], "access.role_not_allowed");
    let detail = error["detail"].as_str().unwrap();
    for expected in ["Viewer", "Team", "Owner", "Admin"] {
        assert!(detail.contains(expected), "{detail}");
    }
    server.stop().await;
}

#[tokio::test]
async fn finish_task_says_reviewer_was_swapped() {
    let (server, owner, _) = tasks::setup().await;
    tasks::space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Research agent").await;
    let task = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":"Reviewer swap"}),
    )
    .await;
    let arguments = json!({
        "task_id":task["task_id"], "state":"done", "reviewer":task["person_id"],
        "result":{"headline":"Ready"}, "idempotency_key":"019b0200-0000-7000-8000-000000000088"
    });
    let result = call(&server, &agent, "finish_task", arguments.clone()).await;
    let note = result["reviewer_note"].as_str().unwrap();
    assert!(note.contains("bob") && note.contains("alice"), "{note}");
    assert_eq!(result["review_request"]["waits_on"]["name"], "alice");
    let repeated = call(&server, &agent, "finish_task", arguments).await;
    assert!(repeated.get("reviewer_note").is_none());
    server.stop().await;
}

#[tokio::test]
async fn list_tasks_says_space_is_archived_when_agent_has_no_other() {
    let (server, owner, agent) = tasks::setup().await;
    let archive = format!("{}/archive", namespace_space_path(SPACE));
    let response = request(
        &server,
        &owner,
        Method::POST,
        &archive,
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let error = call_error(&server, &agent, "list_tasks", json!({})).await;
    assert_eq!(error["code"], "agent.no_space");
    assert!(
        error["detail"].as_str().unwrap().contains("archived"),
        "{error}"
    );
    server.stop().await;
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
async fn claim_task_keeps_holder_name_bare_for_same_persons_other_agent() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let first = authorize_for(&server, &alice, "Claude Code").await;
    let second = authorize_for(&server, &alice, "Claude Code 2").await;
    let task = tasks::create(&server, &first, SPACE, "Held work").await;
    let error = refused_hold(&server, &second, &task, "claim_task").await;
    let detail = error["detail"].as_str().unwrap();
    assert_eq!(error["code"], "task.held");
    assert!(
        detail.starts_with("T-1 is already claimed by Claude Code since ")
            && detail.ends_with(
                " UTC. Tell your person. To help, start a task of your own for your part."
            ),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn create_task_without_space_id_uses_parent_space() {
    let (server, person, agent) = tasks::setup().await;
    let other = create_space(&server, &person, "Ops").await;
    let other_slug = other["slug"].as_str().unwrap();
    join_agent_in_space(&server, &person, &agent, other_slug, "Research agent").await;
    let parent = tasks::create(&server, &agent, SPACE, "Parent work").await;
    let child = call(
        &server,
        &agent,
        "create_task",
        json!({"parent": parent["task_id"], "title": "Child work"}),
    )
    .await;
    assert_eq!(child["space"]["id"], server.space_id());
    server.stop().await;
}

#[tokio::test]
async fn start_task_same_key_with_space_sent_then_omitted_gives_one_task() {
    let (server, person, agent) = tasks::setup().await;
    let key = "019b0000-0000-7000-8000-000000000111";
    let first = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Once only", "idempotency_key": key}),
    )
    .await;
    let second = call(
        &server,
        &agent,
        "start_task",
        json!({"title": "Once only", "idempotency_key": key}),
    )
    .await;
    assert_eq!(second["task_id"], first["task_id"]);
    let other = create_space(&server, &person, "Ops").await;
    let other_slug = other["slug"].as_str().unwrap();
    join_agent_in_space(&server, &person, &agent, other_slug, "Research agent").await;
    let third = call(
        &server,
        &agent,
        "start_task",
        json!({"title": "Once only", "idempotency_key": key}),
    )
    .await;
    assert_eq!(third["task_id"], first["task_id"]);
    let team_tasks = list_page(&server, &person, &tasks_path(), &[]).await;
    assert_eq!(team_tasks["items"].as_array().unwrap().len(), 1);
    let other_tasks = format!("{}/tasks", namespace_space_path(other_slug));
    assert_eq!(
        list_page(&server, &person, &other_tasks, &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn start_task_without_space_id_refuses_active_and_pending_spaces() {
    let (server, person, agent) = tasks::setup().await;
    let created = request(
        &server,
        &person,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name": "Finance", "visibility": "private", "agent_ok": true}),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let finance: Value = created.json().await.unwrap();
    let finance_slug = finance["slug"].as_str().unwrap();
    let finance_id = finance["id"].as_str().unwrap();
    let prompt = list_page(
        &server,
        &person,
        &format!(
            "{}/join-prompt?tool=other",
            namespace_space_path(finance_slug)
        ),
        &[],
    )
    .await;
    let joined = call(
        &server,
        &agent,
        "join_space",
        json!({"name": "Research agent", "code": prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    let error = call_error(&server, &agent, "start_task", json!({"title": "Sensitive"})).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "space_id");
    let detail = error["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains("Team") && detail.contains(server.space_id()),
        "{detail}"
    );
    assert!(
        detail.contains("Finance") && detail.contains(finance_id) && detail.contains("waiting"),
        "{detail}"
    );
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    let finance_tasks = format!("{}/tasks", namespace_space_path(finance_slug));
    assert_eq!(
        list_page(&server, &person, &finance_tasks, &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn start_task_without_space_id_with_only_waiting_join_reports_waiting() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let created = request(
        &server,
        &person,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name": "Ops", "visibility": "private", "agent_ok": true}),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let ops: Value = created.json().await.unwrap();
    let ops_slug = ops["slug"].as_str().unwrap();
    let prompt = list_page(
        &server,
        &person,
        &format!("{}/join-prompt?tool=other", namespace_space_path(ops_slug)),
        &[],
    )
    .await;
    let client = server.register_client("Echo").await;
    let code = server.approve_code(&client).await;
    let agent: Value = server
        .exchange_code(&client, &code)
        .await
        .json()
        .await
        .unwrap();
    let joined = call(
        &server,
        &agent,
        "join_space",
        json!({"name": "Echo", "code": prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    let error = call_error(&server, &agent, "start_task", json!({"title": "Waiting"})).await;
    assert_eq!(error["code"], "agent.join_waiting");
    let detail = error["detail"].as_str().unwrap();
    assert!(
        detail.contains("Echo") && detail.contains("Ops"),
        "{detail}"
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

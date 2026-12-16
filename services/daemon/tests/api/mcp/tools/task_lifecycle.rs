use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, create_space, grant_org_admin,
    join_agent_in_space, list_page, login, namespace_path, request, task_key, upload_ok,
    with_millis,
};
use crate::person_requests::helpers::{proposal_path, requests_path};
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

#[tokio::test]
async fn update_task_follows_allowed_transitions_and_keeps_final_states() {
    let (server, person, agent) = tasks::setup().await;
    for final_state in ["done", "failed", "canceled"] {
        let task = tasks::create(&server, &agent, SPACE, "Work through outcome").await;
        assert_session_work(&server, &agent, &task).await;
        let mut changed = transition(
            &server,
            &agent,
            &task,
            "waiting",
            Some("Awaiting an answer"),
        )
        .await;
        assert!(changed["state_reason"].is_null());
        if final_state == "done" {
            assert_waiting_refusals(&server, &agent, &task, &changed).await;
            assert_eq!(call_error(&server, &agent, "create_task", json!({"space_id":server.space_id(),"title":"Refused plan","parent":task["task_id"]})).await["code"], "task.state_invalid");
        }
        changed = transition(&server, &agent, &task, "working", None).await;
        assert!(changed["state_reason"].is_null());
        let reason = (final_state != "done").then_some("Work stopped");
        changed = transition(&server, &agent, &task, final_state, reason).await;
        assert_final_readback(&server, (&person, &agent), &changed, final_state).await;
    }
    for state in ["done", "failed", "canceled"] {
        let task = tasks::create(&server, &agent, SPACE, "Wait then stop").await;
        transition(&server, &agent, &task, "waiting", Some("Pending answer")).await;
        transition(
            &server,
            &agent,
            &task,
            state,
            (state != "done").then_some("Cannot continue"),
        )
        .await;
        let error = call_error(
            &server,
            &agent,
            "update_task",
            json!({"task_id":task["task_id"],"state":"working"}),
        )
        .await;
        assert_eq!(error["code"], "task.state_invalid");
    }
    server.stop().await;
}

#[tokio::test]
async fn update_task_requires_one_line_reason_before_waiting_or_stopping() {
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
    let response = call_error(&server, &agent, "update_task", json!({"task_id":task["task_id"],"state":"failed","reason":format!("{}password=secret12", "a".repeat(1973))})).await;
    assert_eq!(response["code"], "validation.failed");
    assert!(!response.to_string().contains("secret12"));
    assert_eq!(response["errors"][0]["field"], "reason");
    let changed = call(&server, &agent, "update_task", json!({"task_id":task["task_id"],"state":"failed","reason":"password=secret12","tried":"password=secret12","result":{"headline":"Failed","body":format!("Bearer {}", "abcdefghijklmnop")}})).await;
    assert_eq!(
        changed["state_reason"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(
        changed["failure"],
        json!({
            "reason": "password=[secret removed by Lorebay]",
            "source": "agent",
            "tried": "password=[secret removed by Lorebay]",
            "needs": Value::Null,
            "next": Value::Null
        })
    );
    assert_eq!(
        changed["result"],
        json!({"headline":"Failed","body":"Bearer [secret removed by Lorebay]"})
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
    assert_eq!(call(&server, &agent, "upload_file", report).await, complete);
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
    }
    let mut arguments = json!({"task_id":task["task_id"],"state":state});
    match state {
        "done" => arguments["result"] = json!({"headline":"Work done","body":"Findings"}),
        "failed" => arguments["reason"] = json!(reason.unwrap_or("Stopped")),
        "canceled" => {
            arguments["reason"] = json!({"code":"wont_do","words":reason.unwrap_or("Stopped")});
        }
        _ => {}
    }
    let changed = call(server, agent, "update_task", arguments).await;
    assert_eq!(changed["outcome"], "done");
    assert_eq!(changed["state"], state);
    changed
}

async fn assert_final_readback(
    server: &Server,
    (person, agent): (&Value, &Value),
    changed: &Value,
    final_state: &str,
) {
    assert!(changed["holder"].is_null());
    assert!(changed["ended_at"].is_i64());
    let mut expected = changed.clone();
    let object = expected.as_object_mut().unwrap();
    object.remove("task_title");
    object.remove("outcome");
    object.remove("removed");
    let read_back = call(
        server,
        agent,
        "get_task",
        json!({"task_id":changed["task_id"]}),
    )
    .await;
    assert_eq!(read_back, expected);
    assert_ending_record(&read_back, final_state);
    let error = call_error(
        server,
        agent,
        "update_task",
        json!({"task_id":changed["task_id"],"state":"waiting"}),
    )
    .await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(
        tasks::mcp_task(tasks::read(server, person, changed["key"].as_str().unwrap()).await),
        expected
    );
}

async fn assert_ending_validation(server: &Server, agent: &Value, task: &Value) {
    for (body, field) in [
        (json!({"state":"failed"}), "reason"),
        (
            json!({"state":"failed","reason":{"code":"wont_do","words":"Stop"}}),
            "reason",
        ),
        (
            json!({"state":"canceled","reason":"Plain string"}),
            "reason",
        ),
        (
            json!({"state":"canceled","reason":{"code":"bad","words":"Stop"}}),
            "reason.code",
        ),
        (
            json!({"state":"canceled","reason":{"code":"duplicate","words":"Duplicate"}}),
            "reason.of",
        ),
        (
            json!({"state":"canceled","reason":{"code":"duplicate","words":"Duplicate","of":"T-1"}}),
            "reason.of",
        ),
        (
            json!({"state":"done","result":{"headline":"Done"},"tried":"Checked"}),
            "tried",
        ),
    ] {
        let mut arguments = body;
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(server, agent, "update_task", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], field);
    }
    assert_non_duplicate_of_rejected(server, agent, task).await;
    for bad_reason in ["", "  ", "First\0Second", "First\nSecond", "First\rSecond"] {
        for body in [
            json!({"task_id":task["task_id"],"state":"failed","reason":bad_reason}),
            json!({"task_id":task["task_id"],"state":"canceled","reason":{"code":"wont_do","words":bad_reason}}),
        ] {
            assert_eq!(
                call_error(server, agent, "update_task", body).await["code"],
                "validation.failed"
            );
        }
    }
}

async fn assert_non_duplicate_of_rejected(server: &Server, agent: &Value, task: &Value) {
    for of in ["T-1", "", "  "] {
        let body = json!({
            "task_id": task["task_id"],
            "state": "canceled",
            "reason": {"code": "stopped", "words": "Stopped", "of": of}
        });
        let error = call_error(server, agent, "update_task", body).await;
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
            assert_eq!(
                task["result"],
                json!({"headline":"Work done","body":"Findings"})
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
        "update_task",
        json!({"task_id":task["task_id"],"state":"working"}),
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
        ("update_task", json!({"result":{"headline":"Wrong writer"}})),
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
                .contains("Record your work on your own task.")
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
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Planned work","parent":parent["task_id"]}),
    )
    .await;
    assert_eq!(
        refused_hold(&server, &viewer, &task, "claim_task").await["code"],
        "space.permission_required"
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
    assert!(
        with_millis(task.clone())["state_changed_at"]
            .as_i64()
            .unwrap()
            > 0
    );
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
                "short_link": Value::Null,
            }])
        );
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
    let web = with_millis(
        list_page(
            server,
            agent,
            &format!("{}/{}", tasks_path(), task["key"].as_str().unwrap()),
            &[("include_outline", "true")],
        )
        .await,
    );
    let claimable = call(
        server,
        agent,
        "list_tasks",
        json!({"space_id":server.space_id(),"claimable":true}),
    )
    .await;
    let start = call(server, agent, "get_session_start", json!({})).await;
    assert!(start.get("spaces_next_cursor").is_none());
    assert_eq!(start["agent"]["id"], held["holder_id"]);
    assert_eq!(start["binding"]["agent"], held["holder_id"]);
    let work = start["work"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["space"] == server.space_id())
        .unwrap();
    let row = work["tasks"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["task"]["task_id"] == task["task_id"])
        .unwrap();
    let mut expected = web.clone();
    let object = expected.as_object_mut().unwrap();
    object.remove("space");
    object.remove("outline");
    object.remove("files");
    object.remove("results");
    object.remove("waiting_requests");
    assert_eq!(row["task"], expected);
    assert_eq!(row["space"], web["space"]);
    assert_eq!(row["checkpoints"], web["outline"]);
    assert_eq!(row["files"], web["files"]);
    assert_eq!(
        row["checkpoints"]["items"][0]["headline"],
        "Session progress"
    );
    assert_eq!(row["files"][0]["file_name"], "session.txt");
    assert_eq!(work["claimable"]["items"], claimable["items"]);
    assert!(
        work["claimable"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["task_id"] == planned["task_id"])
    );
    assert!(
        start["waiting"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["request_id"] == pending["id"])
    );
    assert!(work["tasks"]["next_cursor"].is_null());
    assert!(work["claimable"]["next_cursor"].is_null());
    assert!(start.get("space").is_some());
    assert_eq!(start["rules"], json!([]));
    assert_eq!(start["map"]["items"], json!([]));
    assert!(start.get("text").is_some());
    for future in ["goals", "bearings"] {
        assert!(start.get(future).is_none());
    }
}

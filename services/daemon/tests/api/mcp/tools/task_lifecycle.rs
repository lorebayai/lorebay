use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, create_space, join_agent_in_space,
    list_page, login, namespace_path, request, task_key, upload_ok, with_millis,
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
        assert_eq!(changed["state_reason"], "Awaiting an answer");
        changed = transition(&server, &agent, &task, "working", None).await;
        assert!(changed["state_reason"].is_null());
        let reason = (final_state != "done").then_some("Work stopped");
        changed = transition(&server, &agent, &task, final_state, reason).await;
        assert!(changed["holder"].is_null());
        assert!(changed["ended_at"].is_i64());
        if final_state == "done" {
            changed = transition(&server, &agent, &task, "working", None).await;
            assert_eq!(changed["holder"], "Research agent");
            assert!(changed["ended_at"].is_null());
            transition(&server, &agent, &task, "waiting", Some("Awaiting review")).await;
            changed = transition(&server, &agent, &task, "done", None).await;
        }
        let error = call_error(
            &server,
            &agent,
            "update_task",
            json!({"task_id":task["task_id"],"state":"planned"}),
        )
        .await;
        assert_eq!(error["code"], "task.state_invalid");
        assert_eq!(
            tasks::read(&server, &person, task["key"].as_str().unwrap()).await["state"],
            changed["state"]
        );
    }
    for state in ["failed", "canceled"] {
        let task = tasks::create(&server, &agent, SPACE, "Wait then stop").await;
        transition(&server, &agent, &task, "waiting", Some("Pending answer")).await;
        transition(&server, &agent, &task, state, Some("Cannot continue")).await;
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
    for state in ["waiting", "failed", "canceled"] {
        for reason in [
            None,
            Some(""),
            Some("  "),
            Some("First\0Second"),
            Some("First\nSecond"),
            Some("First\rSecond"),
        ] {
            let mut body = json!({"task_id":task["task_id"], "state":state});
            if let Some(reason) = reason {
                body["state_reason"] = json!(reason);
            }
            assert_eq!(
                call_error(&server, &agent, "update_task", body).await["code"],
                "task.reason_invalid"
            );
        }
    }
    let id = task["task_id"].as_str().unwrap();
    assert_problem(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{}/{id}/finish", tasks_path()),
            json!({"state":"done"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["state"],
        "working"
    );
    transition(
        &server,
        &agent,
        &task,
        "waiting",
        Some("Awaiting the person's answer"),
    )
    .await;
    let open = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id(),"own_open":true}),
    )
    .await;
    assert_eq!(open["data"][0]["state"], "waiting");
    server.stop().await;
}

#[tokio::test]
async fn claim_task_moves_planned_task_and_release_restores_planner() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let other = authorize_for(&server, &bob, "Bob worker").await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &tasks_path(),
        json!({"title":"Queued by a person","planned":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let task = response.json::<Value>().await.unwrap();
    let before = tasks::read(&server, &person, &task_key(1)).await;
    assert_attribution(&before, "alice", None);
    assert_eq!(before["state_changed_at"], before["created_at"]);
    assert_eq!(before["state"], "planned");
    assert_eq!(before["planner"], "alice");
    assert!(before["holder"].is_null());
    assert!(before["started_at"].is_null());
    assert_planned_release_refused(&server, &person, &agent, &task).await;
    let claimed = hold(&server, &other, &task, "claim_task").await;
    assert_attribution(&claimed, "bob", Some("Bob worker"));
    assert_eq!(claimed["state_changed_at"], claimed["started_at"]);
    assert_eq!(claimed["person"], "bob");
    assert_eq!(claimed["holder"], "Bob worker");
    assert_eq!(claimed["planner"], "alice");
    let refused = refused_hold(&server, &agent, &task, "claim_task").await;
    assert_eq!(refused["code"], "task.held");
    assert!(refused["message"].as_str().unwrap().contains("Bob worker"));
    let released = hold(&server, &other, &task, "release_task").await;
    assert_attribution(&released, "bob", Some("Bob worker"));
    assert_eq!(released["state"], "planned");
    assert_eq!(released["person"], "alice");
    assert!(released["holder"].is_null());
    hold(&server, &agent, &task, "claim_task").await;
    call(
        &server,
        &agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"],"content":"Started work"}),
    )
    .await;
    assert_eq!(
        refused_hold(&server, &agent, &task, "release_task").await["code"],
        "task.has_work"
    );
    server.stop().await;
}

#[tokio::test]
async fn claim_task_takes_over_and_prior_holder_completes_upload() {
    let (server, person, agent) = tasks::setup().await;
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Agent's queue","planned":true}),
    )
    .await;
    let planned = tasks::read(&server, &person, &task_key(1)).await;
    assert_eq!(planned["planner_agent_name"], "Research agent");
    hold(&server, &agent, &task, "claim_task").await;
    assert_waiting_release_requires_resume(&server, &person, &agent, &task).await;
    assert_non_holder_refusals(&server, &peer, &task).await;
    let file = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id":task["task_id"],"name":"report.txt","description":"Report","size":12}),
    )
    .await;
    assert_eq!(
        refused_hold(&server, &agent, &task, "release_task").await["code"],
        "task.has_work"
    );
    transition(
        &server,
        &agent,
        &task,
        "waiting",
        Some("Awaiting an answer"),
    )
    .await;
    let held = hold(&server, &peer, &task, "claim_task").await;
    assert_eq!(held["state"], "waiting");
    transition(&server, &peer, &task, "working", None).await;
    assert_eq!(held["holder"], "Continuing agent");
    upload_ok(&server, &agent, &file, "Report bytes").await;
    let complete = call(
        &server,
        &agent,
        "upload_file",
        json!({"store_id":file["id"],"sent":12}),
    )
    .await;
    assert_eq!(complete["size"], 12);
    assert_eq!(
        tasks::read(&server, &person, &task_key(1)).await["files"][0]["key"],
        file["key"]
    );
    assert_result_prevents_release(&server, &peer, &task).await;
    server.stop().await;
}

#[tokio::test]
async fn create_request_waits_until_approved_or_withdrawn() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    for (index, decision) in ["approve", "decline", "decline"].into_iter().enumerate() {
        let task = tasks::create(&server, &agent, SPACE, "Wait for Knowledge decision").await;
        let proposed = call(&server, &agent, "create_request", json!({"task_id":task["task_id"],"wait":true,"action":"create","path":format!("guide-{index}"),"summary":"Guide","content":"Guide body"})).await;
        let waiting = tasks::read(&server, &person, task["key"].as_str().unwrap()).await;
        assert_eq!(waiting["state"], "waiting");
        assert_attribution(&waiting, "alice", Some("Research agent"));
        assert!(
            waiting["state_reason"]
                .as_str()
                .unwrap()
                .contains(proposed["key"].as_str().unwrap())
        );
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
            json!({"reason":"Withdrawn by sponsor","revision":1})
        } else {
            json!({"revision":1})
        };
        let decider = if index == 0 { &bob } else { &person };
        let response = request(&server, decider, Method::POST, &path, body).await;
        assert_eq!(response.status(), StatusCode::OK);
        let after = tasks::read(&server, &person, task["key"].as_str().unwrap()).await;
        assert_eq!(after["state"], if index == 2 { "done" } else { "working" });
        if index == 0 {
            assert_agent_waiting_requests(&server, (&person, &bob), &proposed, true).await;
        }
        assert_attribution(
            &after,
            if index == 0 { "bob" } else { "alice" },
            (index == 2).then_some("Research agent"),
        );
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
    let mut arguments = json!({"task_id":task["task_id"],"state":state});
    if let Some(reason) = reason {
        arguments["state_reason"] = json!(reason);
    }
    let changed = call(server, agent, "update_task", arguments).await;
    assert_eq!(changed["state"], state);
    changed
}

async fn hold(server: &Server, agent: &Value, task: &Value, tool: &str) -> Value {
    call(server, agent, tool, json!({"task_id":task["task_id"]})).await
}

async fn refused_hold(server: &Server, agent: &Value, task: &Value, tool: &str) -> Value {
    call_error(server, agent, tool, json!({"task_id":task["task_id"]})).await
}

async fn assert_non_holder_refusals(server: &Server, peer: &Value, task: &Value) {
    for (tool, extra) in [
        ("add_checkpoint", json!({"content":"Wrong writer"})),
        (
            "upload_file",
            json!({"name":"wrong.txt","description":"Wrong writer","size":0}),
        ),
        ("update_task", json!({"result":"Wrong writer"})),
    ] {
        let mut arguments = extra;
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(server, peer, tool, arguments).await;
        assert_eq!(error["code"], "task.not_holder");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains("Research agent")
        );
    }
}

#[tokio::test]
async fn claim_task_refuses_viewer_and_person_cancels_planned_task() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer agent").await;
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Planned work","planned":true}),
    )
    .await;
    assert_eq!(
        refused_hold(&server, &viewer, &task, "claim_task").await["code"],
        "space.permission_required"
    );
    let id = task["task_id"].as_str().unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/{id}/cancel", tasks_path()),
        json!({"reason":"No longer needed"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = tasks::read(&server, &person, &task_key(1)).await;
    assert_eq!(after["state"], "canceled");
    assert_eq!(after["state_reason"], "No longer needed");
    assert!(after["holder"].is_null());
    assert!(after["started_at"].is_null());
    server.stop().await;
}

async fn assert_result_prevents_release(server: &Server, peer: &Value, task: &Value) {
    call(
        server,
        peer,
        "update_task",
        json!({"task_id":task["task_id"],"result":""}),
    )
    .await;
    assert_eq!(
        refused_hold(server, peer, task, "release_task").await["code"],
        "task.has_work"
    );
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

async fn assert_planned_release_refused(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
) {
    let error = refused_hold(server, agent, task, "release_task").await;
    assert_eq!(error["code"], "task.state_invalid");
    assert_eq!(
        error["message"],
        "Operation is not allowed while the task is planned; only a working task can be released"
    );
    assert_eq!(
        tasks::read(server, person, task["key"].as_str().unwrap()).await["state"],
        "planned"
    );
}

async fn assert_waiting_release_requires_resume(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
) {
    let key = task["key"].as_str().unwrap();
    transition(server, agent, task, "waiting", Some("Pending answer")).await;
    let error = refused_hold(server, agent, task, "release_task").await;
    assert_eq!(error["code"], "task.state_invalid");
    assert_eq!(
        error["message"],
        "Operation is not allowed while the task is waiting; resume it first"
    );
    assert_eq!(tasks::read(server, person, key).await["state"], "waiting");
    transition(server, agent, task, "working", None).await;
    let released = hold(server, agent, task, "release_task").await;
    assert_eq!(released["state"], "planned");
    assert_eq!(tasks::read(server, person, key).await["state"], "planned");
    hold(server, agent, task, "claim_task").await;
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
        "create_request",
        json!({
            "task_id":task["task_id"],"wait":true,"action":"create","path":"duplicate-wait",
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
        "waiting"
    );
    let child = appended["proposal_ids"][0].as_str().unwrap();
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{}/decline", proposal_path(server, child).await),
        json!({"revision":1,"reason":"Only the first proposal is needed"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap()["status"], "pending");
    assert_eq!(
        tasks::read(server, person, task["key"].as_str().unwrap()).await["state"],
        "waiting"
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
        assert_eq!(
            nonmember_admin_waiting(server, sponsor, nonmember_admin).await,
            json!([])
        );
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

async fn promote_bob_admin(server: &Server, bob: &Value) {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    use uuid::Uuid;

    let people = list_page(server, bob, &namespace_path("/people"), &[]).await;
    let bob_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("account_person"))
                .value(Alias::new("role"), "admin")
                .and_where(Expr::col(Alias::new("person_id")).eq(Uuid::parse_str(bob_id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

async fn nonmember_admin_waiting(server: &Server, alice: &Value, bob: &Value) -> Value {
    promote_bob_admin(server, bob).await;
    let alice_only = create_space(server, alice, "Alice Only Space", "Sponsor only").await;
    let alice_slug = alice_only["slug"].as_str().unwrap();
    let agent = authorize_for(server, alice, "Research agent").await;
    join_agent_in_space(server, alice, &agent, alice_slug, "Research agent").await;
    let task = tasks::create(server, &agent, alice_slug, "Hidden wait").await;
    let hidden_req = call(
        server,
        &agent,
        "create_request",
        json!({
            "task_id": task["task_id"],
            "wait": true,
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
    bob_json["waiting"].clone()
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
        json!({"task_id":task["task_id"],"content":"Session progress"}),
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
    let planned = call(
        server,
        agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Claimable session work","planned":true}),
    )
    .await;
    let pending = call(server, agent, "create_request", json!({"task_id":task["task_id"],"action":"create","path":format!("session-{}",task["key"].as_str().unwrap()),"summary":"Session question","content":"Pending session decision"})).await;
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
    let requests =
        with_millis(list_page(server, agent, &requests_path(), &[("status", "pending")]).await);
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
    assert_eq!(row["task"], expected);
    assert_eq!(row["space"], web["space"]);
    assert_eq!(row["checkpoints"], web["outline"]);
    assert_eq!(row["files"], web["files"]);
    assert_eq!(
        row["checkpoints"]["items"][0]["content"],
        "Session progress"
    );
    assert_eq!(row["files"][0]["file_name"], "session.txt");
    assert_eq!(work["claimable"]["items"], claimable["data"]);
    assert!(
        work["claimable"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["task_id"] == planned["task_id"])
    );
    assert_eq!(work["requests"]["items"], requests["items"]);
    assert!(
        work["requests"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == pending["id"])
    );
    assert!(work["tasks"]["next_cursor"].is_null());
    assert!(work["claimable"]["next_cursor"].is_null());
    assert!(work["requests"]["next_cursor"].is_null());
    for future in ["goals", "bearings", "rules", "map"] {
        assert!(start.get(future).is_none());
    }
}

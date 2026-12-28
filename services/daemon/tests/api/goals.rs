mod confirmation;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    call, call_error, create_password_session_ok, create_space, join_agent_in_space, list_page,
    login, mcp_call, request,
};
use crate::idempotency::send;
use crate::requests::inbox::wait_for_inbox_update;
use crate::requests::person_requests::arrivals::{
    assert_shared_decision_link, connect_shared_agent,
};
use crate::requests::person_requests::helpers::web_post;
use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;
use crate::tasks::helpers::{create, setup, setup_on, space_member};

const GOALS: &str = "/v1/namespaces/team/spaces/team/goals";

async fn without_achievement_requests() -> Server {
    Server::configured(|config| config["release"]["achievement_requests"] = json!(false)).await
}

fn input() -> Value {
    json!({"title":"Launch plan", "outcome":"The team can use the release", "checks":[{"wording":"The release is usable"}], "due":"2099-12-31"})
}

#[tokio::test]
async fn goals_answer_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let goal_path = "/v1/namespaces/{namespace}/spaces/{space}/goals";
    let context_path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context";
    for (path, schema) in [(goal_path, "GoalSetRequest"), (context_path, "SetRequest")] {
        assert_eq!(
            document["paths"][path]["post"]["requestBody"]["content"]["application/json"]["schema"]
                ["$ref"],
            format!("#/components/schemas/{schema}")
        );
    }
    let schemas = &document["components"]["schemas"];
    assert!(schemas["GoalSetRequest"]["properties"]["checks"].is_object());
    assert!(schemas["SetRequest"]["properties"]["text"].is_object());
    let response = request(&server, &person, Method::POST, GOALS, input()).await;
    let status = response.status();
    let created: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["outcome"], "done");
    let goal = &created;
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(read, mcp);
    let page = list_page(&server, &agent, GOALS, &[]).await;
    let mcp = call(
        &server,
        &agent,
        "list_goals",
        json!({"space_id":goal["space"]["id"]}),
    )
    .await;
    assert_eq!(page, mcp);
    let refused = call_error(&server, &agent, "list_goals", json!({"cursor":"invalid"})).await;
    assert_eq!(refused["errors"][0]["field"], "cursor");
    assert_eq!(refused["detail"], "Send a cursor this list returned.");
    assert_eq!(
        call_error(&server, &agent, "get_goal", json!({"goal_id":"G-1"})).await["code"],
        "not_found.generic"
    );
    server.stop().await;
}

#[tokio::test]
async fn goal_pursuit_answers_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let arguments = json!({"goal_id":goal_id, "idempotency_key":Uuid::now_v7()});
    let pursued = call(&server, &agent, "pursue_goal", arguments.clone()).await;
    assert_eq!(pursued["outcome"], "done", "{pursued}");
    assert_eq!(pursued["pursuer"]["agent"]["name"], "Research agent");
    let again = call(&server, &agent, "pursue_goal", arguments).await;
    assert_eq!(again["pursuer"], pursued["pursuer"]);
    let path = format!("{GOALS}/G-1");
    let read = list_page(&server, &agent, &path, &[]).await;
    assert_eq!(read["pursuer"], pursued["pursuer"]);
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal_id})).await;
    assert_eq!(read, mcp);
    let key = Uuid::now_v7().to_string();
    let release = format!("{path}/release");
    for _ in 0..2 {
        let body = json!({"reason":"Waiting on the partner"});
        let response = send(&server, &agent, (Method::POST, &release, &key), body).await;
        assert_eq!(response.status(), StatusCode::OK);
        let released: Value = response.json().await.unwrap();
        assert_eq!(released["pursuer"], Value::Null);
    }
    let read = list_page(&server, &person, &path, &[]).await;
    assert_eq!(read["released"]["reason"], "Waiting on the partner");
    let stopped = &pursued["pursuer"]["agent"];
    assert_eq!(
        read["released"]["agent"],
        json!({"id":stopped["id"],"name":stopped["name"]})
    );
    assert_eq!(read["released"]["sponsor"], pursued["pursuer"]["sponsor"]);
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal_id})).await;
    assert_eq!(read["released"], mcp["released"]);
    server.stop().await;
}

#[tokio::test]
async fn findings_answer_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id":goal_id})).await;
    let arguments = json!({"goal_id":goal_id, "check_id":goal["terms"]["checks"][0]["id"],
        "verdict":"pass", "evidence":"https://ci.example.com/runs/1", "idempotency_key":Uuid::now_v7()});
    let claimed = call(&server, &agent, "add_finding", arguments.clone()).await;
    assert_eq!(claimed["outcome"], "done", "{claimed}");
    assert_eq!(claimed["check"]["state"], "claimed_pass");
    let again = call(&server, &agent, "add_finding", arguments).await;
    assert_eq!(again["finding"], claimed["finding"]);
    let findings = format!("{GOALS}/G-1/checks/C-1/findings");
    let key = Uuid::now_v7().to_string();
    let mut answers = Vec::new();
    for _ in 0..2 {
        let body = json!({"verdict":"fail", "note":"The export is empty", "wording_version":1});
        let response = send(&server, &person, (Method::POST, &findings, &key), body).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        answers.push(response.json::<Value>().await.unwrap());
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0]["check"]["state"], "failed");
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    let mut mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal_id})).await;
    // The agent's MCP answer also delivers the notice of Alice's finding.
    let arrived = mcp.as_object_mut().unwrap().remove("arrived").unwrap();
    assert_eq!(arrived["items"][0]["kind"], "check_flipped");
    assert_eq!(read, mcp);
    assert_eq!(read["checks"][0], answers[0]["check"]);
    assert_eq!(read["checks"][0]["findings"].as_array().unwrap().len(), 2);
    server.stop().await;
}

#[tokio::test]
async fn join_goal_answers_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let arguments = json!({"goal_id":goal_id, "idempotency_key":Uuid::now_v7()});
    let joined = call(&server, &agent, "join_goal", arguments.clone()).await;
    assert_eq!(joined["outcome"], "done", "{joined}");
    assert_eq!(joined["verifiers"][0]["agent"]["name"], "Research agent");
    let again = call(&server, &agent, "join_goal", arguments).await;
    assert_eq!(again["verifiers"], joined["verifiers"]);
    let path = format!("{GOALS}/G-1");
    let join = format!("{path}/join");
    let response = request(&server, &agent, Method::POST, &join, json!(null)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let read = list_page(&server, &person, &path, &[]).await;
    assert_eq!(read["verifiers"], joined["verifiers"]);
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal_id})).await;
    assert_eq!(read["verifiers"], mcp["verifiers"]);
    server.stop().await;
}

#[tokio::test]
async fn keyed_finding_repeats_after_its_check_is_removed() {
    let (server, person, _) = setup().await;
    request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap();
    let findings = format!("{GOALS}/G-1/checks/C-1/findings");
    let key = Uuid::now_v7().to_string();
    let body = json!({"verdict":"fail", "note":"The export is empty", "wording_version":1});
    let first = send(
        &server,
        &person,
        (Method::POST, &findings, &key),
        body.clone(),
    )
    .await;
    let first: Value = first.error_for_status().unwrap().json().await.unwrap();
    let change = json!({"version":1, "checks":[{"wording":"Legal agrees"}], "remove":["C-1"]});
    request(
        &server,
        &person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        change,
    )
    .await
    .error_for_status()
    .unwrap();
    let again = send(
        &server,
        &person,
        (Method::POST, &findings, &key),
        body.clone(),
    )
    .await;
    assert_eq!(again.status(), StatusCode::CREATED);
    assert_eq!(
        again.json::<Value>().await.unwrap()["finding"],
        first["finding"]
    );
    let new_key = Uuid::now_v7().to_string();
    let fresh = send(&server, &person, (Method::POST, &findings, &new_key), body).await;
    assert_problem(fresh, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn keyed_set_goal_hides_a_private_space_from_an_outsider_agent() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Private goals").await;
    let private = "/v1/namespaces/team/spaces/private-goals/goals";
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let response = if let Some(key) = key {
            send(&server, &agent, (Method::POST, private, &key), input()).await
        } else {
            request(&server, &agent, Method::POST, private, input()).await
        };
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let response = send(
        &server,
        &agent,
        (Method::POST, GOALS, &Uuid::now_v7().to_string()),
        input(),
    )
    .await;
    assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = login(&server, "bob").await;
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let response = if let Some(key) = key {
            send(&server, &viewer, (Method::POST, GOALS, &key), input()).await
        } else {
            request(&server, &viewer, Method::POST, GOALS, input()).await
        };
        let problem =
            assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
        assert_eq!(problem["detail"], "Viewers in Team don't set goals.");
    }
    server.stop().await;
}

#[tokio::test]
async fn goal_writes_answer_on_the_web_api_and_read_the_same_through_mcp() {
    let (server, person, agent) = setup().await;
    let mut terms = input();
    terms["constraints"] = json!("Ask before spending");
    request(&server, &person, Method::POST, GOALS, terms)
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{GOALS}/G-1");
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(
            &server,
            &person,
            (Method::PATCH, &path, &key),
            json!({"version":1,"title":"Changed launch"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["terms"]["version"],
            2
        );
    }
    let response = request(
        &server,
        &person,
        Method::PATCH,
        &path,
        json!({"version":2,"constraints":null}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value = response.json().await.unwrap();
    assert_eq!(value["terms"]["version"], 3);
    assert_eq!(value["terms"]["constraints"], Value::Null);
    finish_goal_writes(&server, &person, &agent, &path).await;
    server.stop().await;
}

async fn finish_goal_writes(server: &Server, person: &Value, agent: &Value, path: &str) {
    let response = request(
        server,
        person,
        Method::PATCH,
        &format!("{path}/gates"),
        json!({"add":{"wording":"Ask first","person":"alice"}}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap()["terms"]["version"],
        4
    );
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/drop"),
        json!({"reason":"Partner pulled out"}),
    )
    .await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(preview["preview"], json!([]));
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/drop"),
        json!({"reason":"Partner pulled out","confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.json::<Value>().await.unwrap()["state"], "dropped");
    reopen_and_read(server, person, agent, path).await;
}

#[tokio::test]
async fn keyed_goal_writes_hide_a_private_space_from_an_outsider_agent() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    create_space(&server, &person, "Private goals").await;
    let private = "/v1/namespaces/team/spaces/private-goals/goals";
    request(&server, &person, Method::POST, private, input())
        .await
        .error_for_status()
        .unwrap();
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let path = format!("{private}/G-1");
        let body = json!({"version":1,"title":"Changed"});
        let response = if let Some(key) = key {
            send(&server, &agent, (Method::PATCH, &path, &key), body).await
        } else {
            request(&server, &agent, Method::PATCH, &path, body).await
        };
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let response = send(
        &server,
        &agent,
        (
            Method::PATCH,
            &format!("{GOALS}/G-1"),
            &Uuid::now_v7().to_string(),
        ),
        json!({"version":1,"title":"Changed"}),
    )
    .await;
    let problem = assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    assert_eq!(
        problem["detail"],
        format!(
            "G-1 is not changed. Only {} can edit G-1.",
            goal["owner"]["name"].as_str().unwrap()
        )
    );
    server.stop().await;
}

async fn reopen_and_read(server: &Server, person: &Value, agent: &Value, path: &str) {
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{path}/reopen"),
        json!({}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let reopened: Value = response.json().await.unwrap();
    assert_eq!(reopened["terms"]["version"], 5);
    let read = list_page(server, agent, path, &[]).await;
    assert_eq!(
        read,
        call(server, agent, "get_goal", json!({"goal_id":reopened["id"]})).await
    );
}

#[tokio::test]
async fn passed_checks_open_achievement_request_by_default() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let requests = "/v1/namespaces/team/requests";
    let waiting = list_page(&server, &person, requests, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"][0]["kind"], "achievement", "{waiting}");
    server.stop().await;
}

#[tokio::test]
async fn passed_checks_open_no_achievement_request_when_turned_off() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["terms"]["checks"][0]["state"], "passed");
    assert!(
        goal["confirmation"]["label"]
            .as_str()
            .unwrap()
            .contains("confirm it's achieved")
    );
    assert_eq!(goal["waiting"], json!([]));
    let requests = "/v1/namespaces/team/requests";
    let waiting = list_page(&server, &person, requests, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn owner_confirms_goal_over_web_api() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let path = format!("{GOALS}/G-1/confirm");
    let claimed = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(&server, &person, (Method::POST, &path, &claimed), json!({})).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            response.json::<Value>().await.unwrap()["outcome"],
            "waiting"
        );
    }
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let response = request(&server, &person, Method::POST, &path, json!({})).await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let confirmed = json!({"revision":preview["preview"][0]["revision"], "confirm":true});
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(
            &server,
            &person,
            (Method::POST, &path, &key),
            confirmed.clone(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Value>().await.unwrap()["state"], "achieved");
    }
    let not_yet = format!("{GOALS}/G-1/not-yet");
    let response = request(
        &server,
        &person,
        Method::POST,
        &not_yet,
        json!({"reason":"No"}),
    )
    .await;
    assert_problem(response, StatusCode::CONFLICT, "goal.state_invalid").await;
    server.stop().await;
}

#[tokio::test]
async fn goal_decisions_answer_the_same_through_web_api_and_mcp() {
    let off = setup_on(without_achievement_requests().await).await;
    let denied = call_error(
        &off.0,
        &off.2,
        "confirm_goal",
        json!({"goal_id": Uuid::now_v7()}),
    )
    .await;
    assert_eq!(denied["code"], "caller.person_only");
    off.0.stop().await;

    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |_| {}).await;
    let (server, person, quill) = setup_on(server).await;
    let juno = authorize_for(&server, &person, "Juno").await;
    let bob = login(&server, "bob").await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob_agent = authorize_for(&server, &bob, "Dusk").await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    call(&server, &quill, "pursue_goal", json!({"goal_id": goal_id})).await;
    assert_goal_decision_refusals(&server, (&quill, &bob, &bob_agent), goal_id).await;
    assert_goal_decision_writes(&server, (&person, &juno, &bob), goal_id).await;
    server.stop().await;
}

async fn assert_goal_decision_refusals(
    server: &Server,
    (quill, bob, bob_agent): (&Value, &Value, &Value),
    goal_id: &str,
) {
    let pass =
        json!({"verdict":"pass", "evidence":"https://ci.example.com/1", "wording_version":1});
    request(
        server,
        bob,
        Method::POST,
        &format!("{GOALS}/G-1/checks/C-1/findings"),
        pass,
    )
    .await
    .error_for_status()
    .unwrap();
    assert_eq!(
        call_error(server, quill, "confirm_goal", json!({"goal_id": goal_id})).await["code"],
        "request.relay_not_allowed"
    );
    let web_kept = request(
        server,
        quill,
        Method::POST,
        &format!("{GOALS}/G-1/confirm"),
        json!({}),
    )
    .await;
    assert_problem(web_kept, StatusCode::FORBIDDEN, "request.relay_not_allowed").await;
    assert_eq!(
        call_error(
            server,
            bob_agent,
            "confirm_goal",
            json!({"goal_id": goal_id})
        )
        .await["code"],
        "access.role_not_allowed"
    );
}

async fn assert_goal_decision_writes(
    server: &Server,
    (person, juno, bob): (&Value, &Value, &Value),
    goal_id: &str,
) {
    assert_eq!(
        call_error(
            server,
            juno,
            "not_yet_goal",
            json!({"goal_id": goal_id, "reason": "No"})
        )
        .await["code"],
        "validation.failed"
    );
    let not_yet = call(
        server,
        juno,
        "not_yet_goal",
        json!({"goal_id": goal_id, "reason": "Not yet", "quote": "Hold"}),
    )
    .await;
    assert_eq!(not_yet["confirmation"]["not_yet"]["reason"], "Not yet");
    let pass =
        json!({"verdict":"pass", "evidence":"https://ci.example.com/1", "wording_version":1});
    request(
        server,
        bob,
        Method::POST,
        &format!("{GOALS}/G-1/checks/C-1/findings"),
        pass,
    )
    .await
    .error_for_status()
    .unwrap();
    let preview = call_error(server, juno, "confirm_goal", json!({"goal_id": goal_id})).await;
    let revision = preview["preview"][0]["revision"].as_i64().unwrap();
    let done = call(
        server,
        juno,
        "confirm_goal",
        json!({"goal_id": goal_id, "revision": revision, "confirm": true, "quote": "Ship G-1"}),
    )
    .await;
    let web_read = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    let mcp_read = call(server, juno, "get_goal", json!({"goal_id": goal_id})).await;
    assert_eq!(web_read, mcp_read);
    assert_eq!(done["state"], "achieved");
    assert_eq!(done["finished"], web_read["finished"]);
    assert_eq!(done["confirmation"], Value::Null);
}

/// G-1 with its one check passed by the pursuing agent; the address and body of that finding.
async fn claim_pass(server: &Server, person: &Value, agent: &Value) -> (String, Value) {
    let goal: Value = request(server, person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(server, agent, "pursue_goal", json!({"goal_id":goal["id"]})).await;
    let pass =
        json!({"verdict":"pass", "evidence":"https://ci.example.com/runs/1", "wording_version":1});
    let findings = format!("{GOALS}/G-1/checks/C-1/findings");
    request(server, agent, Method::POST, &findings, pass.clone())
        .await
        .error_for_status()
        .unwrap();
    (findings, pass)
}

#[tokio::test]
async fn tasks_under_a_goal_answer_the_same_on_the_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let created: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = created["id"].as_str().unwrap();
    let space_id = created["space"]["id"].as_str().unwrap();
    let expected_goal = json!({"id": goal_id, "key": "G-1", "title": "Launch plan"});
    let tasks_path = "/v1/namespaces/team/spaces/team/tasks";
    let web_resp = request(
        &server,
        &agent,
        Method::POST,
        tasks_path,
        json!({"title":"Web task", "goal":"G-1"}),
    )
    .await;
    assert_eq!(web_resp.status(), StatusCode::CREATED);
    let web_created: Value = web_resp.json().await.unwrap();
    assert_eq!(web_created["goal"], expected_goal);
    let mcp_child = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id": space_id, "title": "MCP child", "parent": web_created["task_id"]}),
    )
    .await;
    assert_eq!(mcp_child["goal"], expected_goal);
    let mcp_root = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id": space_id, "title": "MCP task", "goal_id": goal_id}),
    )
    .await;
    assert_eq!(mcp_root["goal"], expected_goal);
    let mcp_unfiled = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id": space_id, "title": "Unfiled task"}),
    )
    .await;
    assert!(mcp_unfiled["goal"].is_null());
    assert_task_and_goal_read_parity(&server, &agent, &mcp_root, goal_id, &expected_goal).await;
    assert_task_list_and_refusal_parity(
        &server,
        (&person, &agent),
        (goal_id, space_id, web_created["task_id"].as_str().unwrap()),
    )
    .await;
    server.stop().await;
}

async fn assert_task_and_goal_read_parity(
    server: &Server,
    agent: &Value,
    mcp_root: &Value,
    goal_id: &str,
    expected_goal: &Value,
) {
    let web_read = list_page(
        server,
        agent,
        &format!(
            "/v1/namespaces/team/spaces/team/tasks/{}",
            mcp_root["key"].as_str().unwrap()
        ),
        &[],
    )
    .await;
    let mcp_read = call(
        server,
        agent,
        "get_task",
        json!({"task_id": mcp_root["task_id"]}),
    )
    .await;
    assert_eq!(web_read["goal"], *expected_goal);
    assert_eq!(mcp_read["goal"], *expected_goal);
    assert_eq!(
        list_page(server, agent, &format!("{GOALS}/G-1"), &[]).await["work"],
        call(server, agent, "get_goal", json!({"goal_id": goal_id})).await["work"]
    );
}

fn task_goal_items(page: &Value) -> Vec<(Value, Value)> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["key"].clone(), item["goal"].clone()))
        .collect()
}

async fn assert_task_list_and_refusal_parity(
    server: &Server,
    (person, agent): (&Value, &Value),
    (goal_id, space_id, parent_id): (&str, &str, &str),
) {
    let tasks_path = "/v1/namespaces/team/spaces/team/tasks";
    let web_g1 = list_page(server, agent, tasks_path, &[("goal", "G-1")]).await;
    let mcp_g1 = call(
        server,
        agent,
        "list_tasks",
        json!({"space_id": space_id, "goal_id": goal_id}),
    )
    .await;
    assert_eq!(task_goal_items(&web_g1).len(), 3);
    assert_eq!(task_goal_items(&web_g1), task_goal_items(&mcp_g1));
    let web_unfiled = list_page(server, agent, tasks_path, &[("goal", "unfiled")]).await;
    let mcp_unfiled = call(
        server,
        agent,
        "list_tasks",
        json!({"space_id": space_id, "goal_id": "unfiled"}),
    )
    .await;
    assert_eq!(task_goal_items(&web_unfiled).len(), 1);
    assert_eq!(task_goal_items(&web_unfiled), task_goal_items(&mcp_unfiled));
    for (tool, args) in [
        (
            "start_task",
            json!({"space_id": space_id, "title": "Bad goal", "goal_id": "G-1"}),
        ),
        (
            "start_task",
            json!({"space_id": space_id, "title": "Missing goal", "goal_id": Uuid::now_v7()}),
        ),
        (
            "list_tasks",
            json!({"space_id": space_id, "goal_id": "G-1"}),
        ),
    ] {
        let err = call_error(server, agent, tool, args).await;
        assert_eq!(err["code"], "validation.failed");
        assert_eq!(err["errors"][0]["field"], "goal_id");
    }
    let child_goal = request(
        server,
        agent,
        Method::POST,
        tasks_path,
        json!({"title": "Child with goal", "parent": parent_id, "goal": "G-1"}),
    )
    .await;
    let problem = assert_problem(
        child_goal,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "goal");
    assert_dropped_goal_task_refusal(server, person, agent, goal_id, space_id).await;
}

async fn assert_dropped_goal_task_refusal(
    server: &Server,
    person: &Value,
    agent: &Value,
    goal_id: &str,
    space_id: &str,
) {
    let tasks_path = "/v1/namespaces/team/spaces/team/tasks";
    let drop_body = json!({"reason":"Stopped", "confirm":true});
    assert_eq!(
        request(
            server,
            person,
            Method::POST,
            &format!("{GOALS}/G-1/drop"),
            drop_body
        )
        .await
        .status(),
        StatusCode::OK
    );
    let late = request(
        server,
        agent,
        Method::POST,
        tasks_path,
        json!({"title":"Late web", "goal":"G-1"}),
    )
    .await;
    assert_eq!(late.status(), StatusCode::CONFLICT);
    assert_problem(late, StatusCode::CONFLICT, "task.goal_not_in_force").await;
    assert_eq!(
        call_error(
            server,
            agent,
            "start_task",
            json!({"space_id": space_id, "title": "Late MCP", "goal_id": goal_id})
        )
        .await["code"],
        "task.goal_not_in_force"
    );
}

#[tokio::test]
async fn rounds_answer_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let mut goal_input = input();
    goal_input["checks"].as_array_mut().unwrap().push(json!({
        "wording": "Latency stays below 120 ms",
        "kind": "target",
        "target": {
            "name": "Latency",
            "unit": "ms",
            "direction": "at_most",
            "baseline": 180.0,
            "target": 120.0
        }
    }));
    let goal: Value = request(&server, &person, Method::POST, GOALS, goal_input)
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let check_id = goal["terms"]["checks"][0]["id"].as_str().unwrap();
    let target_check_id = goal["terms"]["checks"][1]["id"].as_str().unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id":goal_id})).await;

    assert_web_round_parity(&server, &person, &agent, goal_id).await;
    let mcp_key = Uuid::now_v7().to_string();
    let mcp_args = json!({
        "goal_id": goal_id,
        "headline": "MCP round",
        "findings": [
            {"check_id": check_id, "verdict": "fail"},
            {"check_id": target_check_id, "reading": {"value": 118.5, "unit": "ms"}, "evidence": "https://ci.example.com/2"}
        ],
        "idempotency_key": mcp_key
    });
    let mcp_round = call(&server, &agent, "add_round", mcp_args.clone()).await;
    assert_eq!(mcp_round["outcome"], "done");
    assert_eq!(mcp_round["number"], 2);
    assert_eq!(
        mcp_round["findings"][1]["finding"]["reading"]["value"],
        118.5
    );
    assert_eq!(
        call(&server, &agent, "add_round", mcp_args).await,
        mcp_round
    );
    let web_after: Value = request(
        &server,
        &person,
        Method::GET,
        &format!("{GOALS}/G-1"),
        json!(null),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(web_after["checks"][1], mcp_round["findings"][1]["check"]);
    assert_mcp_round_key_refusals(&server, &agent, goal_id).await;
    server.stop().await;
}

async fn assert_mcp_round_key_refusals(server: &Server, agent: &Value, goal_id: &str) {
    for args in [
        json!({"goal_id": goal_id, "headline": "Bad check", "findings": [{"check_id": "C-1", "verdict": "fail"}]}),
        json!({"goal_id": goal_id, "headline": "Bad task", "used": [{"task_id": "T-1", "version": 1}]}),
    ] {
        let refused = call_error(server, agent, "add_round", args).await;
        assert_eq!(refused["code"], "validation.failed", "{refused}");
    }
}

async fn assert_web_round_parity(server: &Server, person: &Value, agent: &Value, goal_id: &str) {
    let key = Uuid::now_v7().to_string();
    let path = format!("{GOALS}/G-1/rounds");
    let body = json!({
        "headline": "Web round",
        "findings": [{"check": "C-1", "verdict": "pass", "evidence": "https://ci.example.com/1", "wording_version": 1}]
    });
    let first_resp = send(server, agent, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(first_resp.status(), StatusCode::CREATED);
    let first: Value = first_resp.json().await.unwrap();
    assert_eq!(first["number"], 1);
    let repeat_resp = send(server, agent, (Method::POST, &path, &key), body).await;
    assert_eq!(repeat_resp.status(), StatusCode::CREATED);
    assert_eq!(first, repeat_resp.json::<Value>().await.unwrap());

    let web_goal: Value = request(
        server,
        person,
        Method::GET,
        &format!("{GOALS}/G-1"),
        json!(null),
    )
    .await
    .json()
    .await
    .unwrap();
    let mcp_goal = call(server, agent, "get_goal", json!({"goal_id":goal_id})).await;
    assert_eq!(web_goal["doing_now"]["headline"], "Web round");
    assert_eq!(web_goal["doing_now"], mcp_goal["doing_now"]);
}

#[tokio::test]
async fn revise_plan_accepts_default_maximum_body() {
    let (server, person, agent) = setup().await;
    let blocker = create(&server, &agent, "team", "Prerequisite").await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = &goal["id"];
    call(&server, &agent, "pursue_goal", json!({"goal_id":goal_id})).await;
    let check = &goal["terms"]["checks"][0]["id"];
    // A known validation refusal checks the whole body without timing a 200-task write.
    let item = json!({
        "title":"\u{8A08}".repeat(200), "brief":"\u{8A08}".repeat(4_000),
        "blocked_by":vec![blocker["task_id"].clone(); 100], "verifies":[check], "milestone":"#1"
    });
    let mut items = vec![item; 200];
    items[199]["blocked_by"][99] = json!("#200");
    let error = call_error(
        &server,
        &agent,
        "revise_plan",
        json!({
            "goal_id":goal_id, "base":0, "reason":"\u{8A08}".repeat(2_000), "round_cap":1,
            "milestones":vec![json!({"name":"\u{8A08}".repeat(200), "serves":[check]}); 50],
            "items":items
        }),
    )
    .await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "items.199.blocked_by");
    server.stop().await;
}

#[tokio::test]
async fn revise_plan_takes_full_plan_in_chinese() {
    let (server, person, agent) = setup().await;
    request(&server, &person, Method::POST, GOALS, input()).await;
    let pursue = format!("{GOALS}/G-1/pursue");
    request(&server, &agent, Method::POST, &pursue, json!(null)).await;
    let text = |characters| "\u{8BA1}".repeat(characters);
    let milestones = vec![json!({"name": text(200)}); 50];
    let items = vec![json!({"title": text(200), "brief": text(4_000)}); 200];
    let full = json!({
        "base": 0,
        "reason": text(2_000),
        "round_cap": 0,
        "milestones": milestones,
        "items": items
    });
    let full_json = serde_json::to_string(&full)
        .unwrap()
        .replace('\u{8BA1}', "\\u8ba1");
    assert!(full_json.len() > 5_000_000);
    let path = format!("{GOALS}/G-1/plan/revisions");
    let token = agent["access_token"].as_str().unwrap();
    let refused = post_raw_json(&server, token, &path, full_json).await;
    let problem = assert_problem(
        refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "round_cap");

    let saved_body = json!({
        "base": 0,
        "reason": text(2_000),
        "items": [{"title": text(200), "brief": text(4_000)}]
    });
    let padding = " ".repeat(1_048_576);
    let saved_json = format!("{padding}{}", serde_json::to_string(&saved_body).unwrap());
    assert!(saved_json.len() > 1_048_576);
    let saved = post_raw_json(&server, token, &path, saved_json).await;
    assert_eq!(saved.status(), StatusCode::CREATED);
    let recorded: Value = saved.json().await.unwrap();
    assert_eq!(recorded["plan"]["number"], 1);
    assert_eq!(recorded["created"].as_array().unwrap().len(), 1);
    server.stop().await;
}

async fn post_raw_json(server: &Server, token: &str, path: &str, body: String) -> Response {
    server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(token)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn plan_limits_follow_the_server_settings() {
    let configured = Server::configured(|config| {
        config["tasks"]["advanced"] = json!({"goal_plan_items": 2, "goal_plan_milestones": 1});
    })
    .await;
    let (server, person, agent) = setup_on(configured).await;
    request(&server, &person, Method::POST, GOALS, input()).await;
    let pursue = format!("{GOALS}/G-1/pursue");
    request(&server, &agent, Method::POST, &pursue, json!(null)).await;
    let item = json!({"title": "Draft", "brief": "Draft copy."});
    let milestone = json!({"name": "Launch"});
    let path = format!("{GOALS}/G-1/plan/revisions");

    let token = agent["access_token"].as_str().unwrap();
    let listed: Value = mcp_call(&server, "tools/list", NEWEST_VERSION, token)
        .await
        .json()
        .await
        .unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    let revise = tools.iter().find(|t| t["name"] == "revise_plan").unwrap();
    let description = revise["description"].as_str().unwrap();
    assert!(
        description.contains("At most 1 milestones, 2 items"),
        "{description}"
    );
    for (body, field, detail) in [
        (
            json!({"base": 0, "reason": "R", "items": vec![item.clone(); 3]}),
            "items",
            "Give at most 2 items.",
        ),
        (
            json!({"base": 0, "reason": "R", "milestones": vec![milestone.clone(); 2]}),
            "milestones",
            "Give at most 1 milestone.",
        ),
    ] {
        let response = request(&server, &agent, Method::POST, &path, body).await;
        let problem = assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert_eq!(problem["errors"][0]["detail"], detail);
    }
    let body = json!({"base": 0, "reason": "R", "milestones": [milestone], "items": vec![item; 2]});
    let response = request(&server, &agent, Method::POST, &path, body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn plans_answer_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let second = server.authorize_agent("Ledger").await;
    let space_id = goal["space"]["id"].as_str().unwrap();
    join_agent_in_space(&server, &person, &second.tokens, space_id, "Ledger").await;
    let web_rev = assert_web_plan_and_repeat(&server, &agent).await;
    let goal_id = goal["id"].as_str().unwrap();
    let pursued = pursue_on_both(&server, &agent, goal_id).await;
    assert_eq!(pursued["plan"], web_rev["plan"]);
    assert_eq!(
        web_rev["plan"]["items"][0]["planned_by_sponsor"],
        pursued["pursuer"]["sponsor"]
    );
    let check_id = goal["terms"]["checks"][0]["id"].as_str().unwrap();
    assert_mcp_plan_and_takeover(
        &server,
        (&agent, &second.tokens),
        (goal_id, check_id),
        &web_rev,
    )
    .await;
    server.stop().await;
}

async fn assert_web_plan_and_repeat(server: &Server, agent: &Value) -> Value {
    let pursue_key = Uuid::now_v7().to_string();
    let first_pursue = send(
        server,
        agent,
        (Method::POST, &format!("{GOALS}/G-1/pursue"), &pursue_key),
        json!(null),
    )
    .await;
    assert_eq!(first_pursue.status(), StatusCode::OK);
    let p1: Value = first_pursue.json().await.unwrap();
    assert_eq!(p1["plan"], Value::Null);
    let web_key = Uuid::now_v7().to_string();
    let plan_path = format!("{GOALS}/G-1/plan/revisions");
    let web_body = json!({
        "base": 0,
        "reason": "Initial web plan",
        "milestones": [{"name": "Launch", "serves": ["C-1"]}],
        "items": [{"title": "Draft", "brief": "Draft copy.", "milestone": "#1", "verifies": ["C-1"]}]
    });
    let r1 = send(
        server,
        agent,
        (Method::POST, &plan_path, &web_key),
        web_body.clone(),
    )
    .await;
    assert_eq!(r1.status(), StatusCode::CREATED);
    let web_rev: Value = r1.json().await.unwrap();
    assert_eq!(
        send(
            server,
            agent,
            (Method::POST, &plan_path, &web_key),
            web_body
        )
        .await
        .json::<Value>()
        .await
        .unwrap(),
        web_rev
    );
    web_rev
}

/// The goal and its plan, asserted to read the same on the Web API and MCP.
async fn pursue_on_both(server: &Server, agent: &Value, goal_id: &str) -> Value {
    let path = format!("{GOALS}/G-1/pursue");
    let web: Value = request(server, agent, Method::POST, &path, json!(null))
        .await
        .json()
        .await
        .unwrap();
    let mcp = call(server, agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    assert_eq!(web, mcp);
    web
}

async fn assert_mcp_plan_and_takeover(
    server: &Server,
    (agent, agent2): (&Value, &Value),
    (goal_id, check_id): (&str, &str),
    web_rev: &Value,
) {
    let bad = call_error(
        server,
        agent,
        "revise_plan",
        json!({"goal_id": goal_id, "base": 1, "reason": "Bad", "items": [{"task_id": "T-1"}]}),
    )
    .await;
    assert_eq!(bad["code"], "validation.failed", "{bad}");
    let mcp_key = Uuid::now_v7().to_string();
    let args = json!({
        "goal_id": goal_id,
        "base": 1,
        "reason": "MCP update",
        "items": [{"task_id": web_rev["created"][0]["task_id"], "verifies": [check_id]}],
        "idempotency_key": mcp_key
    });
    let m1 = call(server, agent, "revise_plan", args.clone()).await;
    assert_eq!(m1["plan"]["number"], 2);
    assert_eq!(call(server, agent, "revise_plan", args).await, m1);
    let pursued = pursue_on_both(server, agent, goal_id).await;
    assert_eq!(pursued["plan"], m1["plan"]);
    let release_path = format!("{GOALS}/G-1/release");
    request(
        server,
        agent,
        Method::POST,
        &release_path,
        json!({"reason": "Hand off"}),
    )
    .await;
    let take_args = json!({"goal_id": goal_id, "idempotency_key": Uuid::now_v7()});
    let taken = call(server, agent2, "pursue_goal", take_args.clone()).await;
    assert_eq!(taken["plan"]["number"], 2);
    assert!(
        taken["say"]
            .as_str()
            .is_some_and(|s| s.contains("Read back its plan"))
    );
    assert_eq!(call(server, agent2, "pursue_goal", take_args).await, taken);
}

#[tokio::test]
async fn agent_proposes_goal_and_owner_approves_it() {
    let (server, person, agent) = setup().await;
    let proposed = json!({
        "title":"Launch plan", "outcome":{"parts":[{"quoted":"Ship the release"},{"inferred":" for the team"}]},
        "checks":[{"wording":{"parts":[{"inferred":"The release is usable"}]}}], "due":"2099-12-31", "budget":{"amount":400,"unit":"usd"}
    });
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/propose"),
        proposed,
    )
    .await;
    let status = response.status();
    let goal: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{goal}");
    assert_eq!(goal["state"], "proposed");
    assert_eq!(
        goal["terms"]["outcome"]["parts"][1]["inferred"],
        " for the team"
    );
    assert_eq!(
        goal["terms"]["budget"]["words"]["parts"][0]["inferred"],
        "400 usd"
    );
    assert_proposal_search(&server, &person, &goal).await;
    let request_id = &goal["proposed"]["request"]["id"];
    let approved = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/approve"),
        json!({"request":request_id,"version":1}),
    )
    .await;
    let status = approved.status();
    let approved: Value = approved.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["state"], "active");
    assert_eq!(
        approved["revision"].as_i64(),
        goal["revision"].as_i64().map(|revision| revision + 1)
    );
    let pursued = call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    assert_eq!(pursued["outcome"], "done", "{pursued}");
    server.stop().await;
}

#[tokio::test]
async fn approved_proposal_opens_period_one_and_refused_or_declined_opens_none() {
    let (server, person, agent) = setup().await;
    let g1 = propose_via_http(&server, &agent).await;
    assert!(g1["next_update_due"].is_null());
    call_error(
        &server,
        &agent,
        "approve_goal",
        json!({"goal_id":g1["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    let wrong = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/approve"),
        json!({"version":99}),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::CONFLICT);
    assert!(
        list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await["next_update_due"]
            .is_null()
    );
    approve_via_http(&server, &person, "G-1", 1).await;
    call(&server, &agent, "pursue_goal", json!({"goal_id":g1["id"]})).await;
    assert!(
        list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await["next_update_due"]
            .is_string()
    );
    let update = call(
        &server,
        &agent,
        "add_goal_update",
        json!({"goal_id":g1["id"],"headline":"First period","health":"on_track"}),
    )
    .await;
    assert_eq!(update["period"], 1, "{update}");
    propose_via_http(&server, &agent).await;
    let declined: Value = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-2/decline"),
        json!({"version":1,"reason":"Not now"}),
    )
    .await
    .json()
    .await
    .unwrap();
    assert!(declined["next_update_due"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn approval_not_me_from_off_track_emits_no_recovery_notice_and_reapproval_opens_next_period()
{
    let (server, person, agent) = setup().await;
    let juno = setup_juno_relay(&server, &person).await;
    let g1 = propose_via_http(&server, &agent).await;
    call(
        &server,
        &juno,
        "approve_goal",
        json!({"goal_id":g1["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    call(&server, &agent, "pursue_goal", json!({"goal_id":g1["id"]})).await;
    post_finding(&server, &person, "G-1", "fail", "Blocked").await;
    let req_id = g1["proposed"]["request"]["id"].as_str().unwrap();
    take_back_proposal_via_agent(&server, &person, &juno, req_id).await;
    let returned = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(returned["state"], "proposed");
    assert!(returned["finished"].is_null());
    assert!(returned["next_update_due"].is_null());
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let approved = web_post(
        &server,
        &web,
        &format!("{GOALS}/G-1/approve"),
        json!({"version":2}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    post_finding(&server, &person, "G-1", "pass", "Fixed").await;
    call(&server, &agent, "pursue_goal", json!({"goal_id":g1["id"]})).await;
    let update = call(
        &server,
        &agent,
        "add_goal_update",
        json!({"goal_id":g1["id"],"headline":"Reapproved","health":"off_track"}),
    )
    .await;
    assert_eq!(update["period"], 2, "{update}");
    let token = person["access_token"].as_str().unwrap();
    let goal_inbox = wait_for_inbox_update(
        &server,
        token,
        "/v1/namespaces/team/inbox?kind=goals",
        |i| {
            i["text"]
                .as_str()
                .is_some_and(|t| t.contains("is Off track"))
        },
    )
    .await
    .unwrap();
    assert!(
        !goal_inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["text"].as_str().is_some_and(|t| t.contains("no longer"))),
        "{goal_inbox}"
    );
    server.stop().await;
}

#[tokio::test]
async fn decline_not_me_opens_no_period_before_approval() {
    let (server, person, agent) = setup().await;
    let juno = setup_juno_relay(&server, &person).await;
    let g1 = propose_via_http(&server, &agent).await;
    call(
        &server,
        &juno,
        "decline_goal",
        json!({"goal_id":g1["id"],"version":1,"reason":"Not now","quote":"Not now"}),
    )
    .await;
    let req_id = g1["proposed"]["request"]["id"].as_str().unwrap();
    take_back_proposal_via_agent(&server, &person, &juno, req_id).await;
    assert!(
        list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await["next_update_due"]
            .is_null()
    );
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let approved = web_post(
        &server,
        &web,
        &format!("{GOALS}/G-1/approve"),
        json!({"version":2}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    call(&server, &agent, "pursue_goal", json!({"goal_id":g1["id"]})).await;
    let update = call(
        &server,
        &agent,
        "add_goal_update",
        json!({"goal_id":g1["id"],"headline":"After decline","health":"on_track"}),
    )
    .await;
    assert_eq!(update["period"], 1, "{update}");
    server.stop().await;
}

async fn setup_juno_relay(server: &Server, person: &Value) -> Value {
    let space = list_page(server, person, "/v1/namespaces/team/spaces/team", &[]).await;
    let juno = authorize_claude_agent(server, person, "Juno").await;
    join_agent_in_space(server, person, &juno, space["id"].as_str().unwrap(), "Juno").await;
    juno
}

async fn post_finding(server: &Server, person: &Value, key: &str, verdict: &str, note: &str) {
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/{key}/checks/C-1/findings"),
        json!({"verdict":verdict,"note":note,"wording_version":1}),
    )
    .await
    .error_for_status()
    .unwrap();
}

async fn propose_via_http(server: &Server, agent: &Value) -> Value {
    let proposed = json!({"title":"Launch plan","outcome":{"parts":[{"quoted":"Ship the release"}]},"checks":[{"wording":{"parts":[{"inferred":"The release is usable"}]}}],"due":"2099-12-31"});
    let response = request(
        server,
        agent,
        Method::POST,
        &format!("{GOALS}/propose"),
        proposed,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn approve_via_http(server: &Server, person: &Value, key: &str, version: i64) {
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/{key}/approve"),
        json!({"version":version}),
    )
    .await
    .error_for_status()
    .unwrap();
}

async fn take_back_proposal_via_agent(server: &Server, owner: &Value, agent: &Value, req_id: &str) {
    let path = format!("/v1/namespaces/team/spaces/team/requests/{req_id}");
    let current = list_page(server, owner, &path, &[]).await;
    let decision = &current["resolution"]["not_me"]["decision"];
    let first = call_error(
        server,
        agent,
        "not_me_request",
        json!({"request_id":req_id,"decision":decision}),
    )
    .await;
    call(
        server,
        agent,
        "not_me_request",
        json!({"request_id":req_id,"decision":decision,"confirm":true,"preview":first["preview"],"quote":"Not my approval"}),
    )
    .await;
}

#[tokio::test]
async fn goal_proposal_answers_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let space = list_page(&server, &person, "/v1/namespaces/team/spaces/team", &[]).await;
    let proposed = json!({"space_id":space["id"],"title":"Launch plan", "outcome":{"parts":[{"quoted":"Ship the release"}]},"checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],"due":"2099-12-31"});
    let goal = call(&server, &agent, "propose_goal", proposed).await;
    assert_eq!(goal["outcome"], "done", "{goal}");
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(read, mcp);
    let refused = call_error(
        &server,
        &agent,
        "approve_goal",
        json!({"goal_id":goal["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    assert_eq!(refused["code"], "request.relay_not_allowed");
    let declined = call(
        &server,
        &agent,
        "decline_goal",
        json!({"goal_id":goal["id"],"version":1,"reason":"Not now","quote":"Not now"}),
    )
    .await;
    assert_eq!(declined["state"], "declined", "{declined}");
    assert_eq!(
        declined["revision"].as_i64(),
        read["revision"].as_i64().map(|revision| revision + 1)
    );
    let proposal = list_page(
        &server,
        &person,
        &format!(
            "/v1/namespaces/team/spaces/team/requests/{}",
            read["proposed"]["request"]["key"].as_str().unwrap()
        ),
        &[],
    )
    .await;
    assert!(
        proposal.to_string().contains("which proposed it"),
        "{proposal}"
    );
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "declined");
    server.stop().await;
}

#[tokio::test]
async fn goal_views_separate_active_proposed_and_declined() {
    let (server, person, agent) = setup().await;
    let proposed = json!({"title":"Launch plan","outcome":{"parts":[{"quoted":"Ship the release"}]},"checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],"due":"2099-12-31"});
    for _ in 0..2 {
        let response = request(
            &server,
            &agent,
            Method::POST,
            &format!("{GOALS}/propose"),
            proposed.clone(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-2/decline"),
        json!({"version":1,"reason":"Not now"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = request(&server, &person, Method::POST, GOALS, input()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let active = list_page(&server, &person, GOALS, &[("view", "active")]).await;
    let declined = list_page(&server, &person, GOALS, &[("state", "declined")]).await;
    let keys = |page: &Value| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|goal| goal["key"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (keys(&active), keys(&declined)),
        (vec![json!("G-3")], vec![json!("G-2")])
    );
    server.stop().await;
}

async fn assert_proposal_search(server: &Server, person: &Value, goal: &Value) {
    let key = goal["proposed"]["request"]["key"].as_str().unwrap();
    let proposal = list_page(
        server,
        person,
        &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
        &[],
    )
    .await;
    assert!(proposal["achievement_title"].is_null());
    let matches = list_page(server, person, "/v1/namespaces/team/search", &[("q", key)]).await;
    assert_eq!(matches["groups"][0]["kind"], "request", "{matches}");
    assert_eq!(
        matches["groups"][0]["items"][0]["name"], "Launch plan",
        "{matches}"
    );
}

#[tokio::test]
async fn person_cannot_propose_goal_with_or_without_a_key() {
    let (server, person, _) = setup().await;
    for key in [None, Some(Uuid::now_v7().to_string())] {
        let proposed = json!({"title":"Launch plan","outcome":{"parts":[{"quoted":"Ship the release"}]},
            "checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],"due":"2099-12-31"});
        let response = if let Some(key) = key {
            send(
                &server,
                &person,
                (Method::POST, &format!("{GOALS}/propose"), &key),
                proposed,
            )
            .await
        } else {
            request(
                &server,
                &person,
                Method::POST,
                &format!("{GOALS}/propose"),
                proposed,
            )
            .await
        };
        let refused =
            assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
        assert_eq!(
            refused["detail"],
            "Only agents propose goals. Set yours with lorebay goal set."
        );
    }
    let goals = list_page(&server, &person, GOALS, &[]).await;
    assert!(goals["items"].as_array().unwrap().is_empty());
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_goal_decision_refusals_link_request() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let id = goal["waiting"][0]["request"]["id"].as_str().unwrap();
    let shared = connect_shared_agent(&server, &person).await;
    for (tool, action, input) in [
        (
            "confirm_goal",
            "confirm",
            json!({"request":id,"revision":goal["revision"],"confirm":true,"quote":"Confirm"}),
        ),
        (
            "not_yet_goal",
            "not-yet",
            json!({"request":id,"reason":"Needs work","quote":"Not yet"}),
        ),
    ] {
        let error = assert_problem(
            request(
                &server,
                &shared,
                Method::POST,
                &format!("{GOALS}/G-1/{action}"),
                input.clone(),
            )
            .await,
            StatusCode::FORBIDDEN,
            "request.relay_not_allowed",
        )
        .await;
        assert_shared_decision_link(&server, &error, id);
        let mut args = input;
        args.as_object_mut().unwrap().remove("confirm");
        args["goal_id"] = goal["id"].clone();
        let error = call_error(&server, &shared, tool, args).await;
        assert_shared_decision_link(&server, &error, id);
    }
    let current = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(current["state"], goal["state"]);
    assert_eq!(current["waiting"], goal["waiting"]);
    server.stop().await;
}

#[tokio::test]
async fn goal_context_and_binding_answer_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let args = json!({"goal_id":goal["id"]});
    for (suffix, tool) in [
        ("bearings", "get_goal_bearings"),
        ("dead-ends", "get_goal_dead_ends"),
        ("done-condition", "get_goal_done_condition"),
    ] {
        let response = request(
            &server,
            &agent,
            Method::GET,
            &format!("{GOALS}/G-1/{suffix}"),
            Value::Null,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{suffix}");
        let read: Value = response.json().await.unwrap();
        let mcp = call(&server, &agent, tool, args.clone()).await;
        assert_eq!(read, mcp);
        assert_eq!(read["id"], goal["id"]);
    }
    let pursued = call(&server, &agent, "pursue_goal", args.clone()).await;
    assert!(
        pursued["bearings"]["text"]
            .as_str()
            .unwrap()
            .starts_with("G-1 · terms v1")
    );
    let path = format!("{GOALS}/G-1/bind");
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = send(
            &server,
            &agent,
            (Method::POST, &path, &key),
            json!({"goal_mode":"Work until the release is usable"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bound: Value = response.json().await.unwrap();
        assert_eq!(bound["bearings"]["id"], goal["id"]);
        assert!(
            bound["goal_mode"]["words"]
                .as_str()
                .unwrap()
                .contains("goal mode toward G-1")
        );
    }
    let bound = call(&server, &agent, "bind_goal", json!({"goal_id":goal["id"], "goal_mode":"Finish the release", "idempotency_key":Uuid::now_v7()})).await;
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(bound["goal_mode"], read["pursuer"]["goal_mode"]);
    server.stop().await;
}

#[tokio::test]
async fn bearings_compact_requests_and_history_before_cutting_checks() {
    let (server, person) = bearings_cut_fixture().await;
    let bearings = list_page(&server, &person, &format!("{GOALS}/G-1/bearings"), &[]).await;
    let text = bearings["text"].as_str().unwrap();
    assert!(text.chars().count() <= 4_000, "{text}");
    assert!(!text.contains("R-"), "requests must compact first: {text}");
    assert!(
        !text.contains("D-1 Older"),
        "old decisions must go first: {text}"
    );
    assert!(
        !text.contains("Ruled out:"),
        "dead ends must go before checks: {text}"
    );
    assert!(text.contains("D-2 Newest"), "{text}");
    assert!(text.contains("more checks at"), "{text}");
    server.stop().await;
}

#[tokio::test]
async fn keyed_goal_binding_survives_release_and_another_pursuit() {
    for channel in ["web", "mcp"] {
        let (server, person, agent) = setup().await;
        let goal: Value = request(&server, &person, Method::POST, GOALS, input())
            .await
            .json()
            .await
            .unwrap();
        let args = json!({"goal_id":goal["id"]});
        call(&server, &agent, "pursue_goal", args.clone()).await;
        let binding = json!({"goal_id":goal["id"], "goal_mode":"Finish the release", "idempotency_key":Uuid::now_v7()});
        let first = binding_on_channel(&server, &agent, channel, binding.clone()).await;
        call(
            &server,
            &agent,
            "release_goal",
            json!({"goal_id":goal["id"], "reason":"Hand off"}),
        )
        .await;
        let second = server.authorize_agent("Ledger").await;
        join_agent_in_space(
            &server,
            &person,
            &second.tokens,
            goal["space"]["id"].as_str().unwrap(),
            "Ledger",
        )
        .await;
        for caller in [None, Some(&second.tokens)] {
            if let Some(caller) = caller {
                call(&server, caller, "pursue_goal", args.clone()).await;
                call(
                    &server,
                    caller,
                    "bind_goal",
                    json!({"goal_id":goal["id"], "goal_mode":"Ledger's mode"}),
                )
                .await;
            }
            let repeat = binding_on_channel(&server, &agent, channel, binding.clone()).await;
            assert_eq!(repeat["goal_mode"], first["goal_mode"]);
            let fresh = call(&server, &agent, "get_goal_bearings", args.clone()).await;
            assert_eq!(repeat["bearings"], fresh);
        }
        server.stop().await;
    }
}

async fn binding_on_channel(server: &Server, agent: &Value, channel: &str, args: Value) -> Value {
    if channel == "mcp" {
        return call(server, agent, "bind_goal", args).await;
    }
    let path = format!("{GOALS}/G-1/bind");
    let response = send(
        server,
        agent,
        (
            Method::POST,
            &path,
            args["idempotency_key"].as_str().unwrap(),
        ),
        json!({"goal_mode": args["goal_mode"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn bearings_cut_fixture() -> (Server, Value) {
    let (server, person, agent) = setup().await;
    let mut body = input();
    body["checks"] = json!(
        (1..=12)
            .map(|i| json!({
                "wording": format!("Check {i} {}", "x".repeat(298))
            }))
            .collect::<Vec<_>>()
    );
    let goal: Value = request(&server, &person, Method::POST, GOALS, body)
        .await
        .json()
        .await
        .unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    for i in 1..=12 {
        request(
            &server,
            &person,
            Method::POST,
            &format!("{GOALS}/G-1/checks/C-{i}/findings"),
            json!({"verdict":"pass", "evidence":"https://ci.example.com/pass", "wording_version":1}),
        )
        .await
        .error_for_status()
        .unwrap();
    }
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(!read["waiting"].as_array().unwrap().is_empty());
    call(
        &server,
        &agent,
        "add_round",
        json!({"goal_id":goal["id"], "headline":"Choose",
        "decisions":[{"choice":"Older"}, {"choice":"Newest", "dead_ends":"Old path"}]}),
    )
    .await;
    (server, person)
}

#[tokio::test]
async fn goal_binding_fits_dense_dead_end_history() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id": goal["id"]}),
    )
    .await;
    call(
        &server,
        &agent,
        "add_round",
        json!({"goal_id": goal["id"], "headline": "Rule out launch paths",
            "decisions": [{"choice": "Use the staged launch", "dead_ends": "x\n".repeat(9_000)}]}),
    )
    .await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-1/bind"),
        json!({"goal_mode": "Complete the staged launch"}),
    )
    .await;
    let status = response.status();
    let bound: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{bound}");
    let text = bound["bearings"]["text"].as_str().unwrap();
    assert!(text.chars().count() <= 4_000, "{text}");
    assert!(text.contains("D-1 Use the staged launch"), "{text}");
    assert!(text.contains("more dead ends"), "{text}");
    server.stop().await;
}

#[tokio::test]
async fn done_condition_keeps_evidence_requirements_for_each_check_kind() {
    let (server, person, agent) = setup().await;
    let mut body = input();
    body["checks"] = done_condition_checks("CI report", "ready");
    let goal: Value = request(&server, &person, Method::POST, GOALS, body)
        .await
        .json()
        .await
        .unwrap();
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1/done-condition"), &[]).await;
    let decider = goal["terms"]["checks"][2]["decider"]["name"]
        .as_str()
        .unwrap();
    let text = read["text"].as_str().unwrap();
    assert!(
        text.starts_with("G-1 in team, terms v1: The team can use the release\n"),
        "{text}"
    );
    let checks = format!(
        "\nC-1 Pass/fail ready · evidence: a link · needs: CI report\n\
C-2 Target ready · at most 120 ms · baseline 180 ms · a reading in ms · needs: CI report\n\
C-3 Judgment ready · {decider} decides · needs: CI report\n\
C-4 No requirement · evidence: a link\n\
C-5 Blank requirement · evidence: a link\n{}",
        goal["short_link"].as_str().unwrap()
    );
    assert!(text.ends_with(&checks), "{text}");
    server.stop().await;
}

#[tokio::test]
async fn done_condition_drops_evidence_before_outcome_and_checks() {
    let (server, person, agent) = setup().await;
    for (number, width) in [(1, 800), (2, 1_500)] {
        let mut body = input();
        let outcome = format!("Outcome {}", "ö".repeat(900));
        body["outcome"] = json!(outcome);
        body["checks"] = done_condition_checks(&"é".repeat(1_500), &"x".repeat(width));
        let goal: Value = request(&server, &person, Method::POST, GOALS, body)
            .await
            .json()
            .await
            .unwrap();
        let read = list_page(
            &server,
            &agent,
            &format!("{GOALS}/G-{number}/done-condition"),
            &[],
        )
        .await;
        let text = read["text"].as_str().unwrap();
        assert!(text.chars().count() <= 4_000, "{text}");
        assert!(
            text.starts_with(&format!("G-{number} in team, terms v1:")),
            "{text}"
        );
        assert!(text.contains(" · evidence: a link"), "{text}");
        if number == 1 {
            assert!(
                text.contains(&outcome),
                "outcome must outlast evidence: {text}"
            );
            for (index, kind) in [(1, "Pass/fail"), (2, "Target"), (3, "Judgment")] {
                assert!(
                    text.contains(&format!("C-{index} {kind} {} ·", "x".repeat(width))),
                    "checks must outlast evidence: {text}"
                );
            }
            assert!(
                text.contains("C-5 Blank requirement · evidence: a link"),
                "{text}"
            );
            assert!(!text.contains("more checks at"), "{text}");
        } else {
            assert!(!text.contains(&outcome), "{text}");
            assert!(
                text.contains(&format!(
                    "more checks at {}",
                    goal["short_link"].as_str().unwrap()
                )),
                "{text}"
            );
        }
        assert!(!text.contains(" · needs:"), "{text}");
    }
    server.stop().await;
}

fn done_condition_checks(evidence: &str, wording: &str) -> Value {
    json!([
        {"wording": format!("Pass/fail {wording}"), "evidence_needed": evidence},
        {"wording": format!("Target {wording}"), "kind": "target", "evidence_needed": evidence,
         "target": {"name": "Latency", "unit": "ms", "direction": "at_most", "baseline": 180.0, "target": 120.0}},
        {"wording": format!("Judgment {wording}"), "kind": "judgment", "evidence_needed": evidence},
        {"wording": "No requirement"},
        {"wording": "Blank requirement", "evidence_needed": " \n "}
    ])
}

#[tokio::test]
async fn spend_reports_answer_on_both_channels_and_set_health() {
    let (server, person, agent) = setup().await;
    let mut new_goal = input();
    new_goal["budget"] = json!({"amount":400,"unit":"ÖRE","words":"400 ÖRE"});
    let response = request(&server, &person, Method::POST, GOALS, new_goal).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let path = format!("{GOALS}/G-1/spend-reports");
    let spend = json!({"amount":410,"unit":"ÖRE","basis":"metered","as_of":"2026-01-01T00:00:00Z"});
    let key = Uuid::now_v7().to_string();
    let response = send(&server, &agent, (Method::POST, &path, &key), spend.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let recorded: Value = response.json().await.unwrap();
    let again = send(&server, &agent, (Method::POST, &path, &key), spend.clone()).await;
    assert_eq!(again.json::<Value>().await.unwrap(), recorded);
    let mut arguments = spend;
    arguments["goal_id"] = goal["id"].clone();
    let mcp = call(&server, &agent, "add_spend_report", arguments).await;
    for field in ["amount", "unit", "basis", "as_of", "outcome"] {
        assert_eq!(mcp[field], recorded[field]);
    }
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["spend"]["total"]["amount"], 410.0);
    assert_eq!(read["health"]["health"], "off_track");
    assert_eq!(read["health"]["reason"], "Spend 103% of budget");
    let mcp = call(
        &server, &agent, "add_spend_report",
        json!({"goal_id":goal["id"],"amount":420,"unit":"öre","basis":"metered","as_of":"2026-01-02T00:00:00Z"}),
    ).await;
    assert_eq!(mcp["unit"], "öre");
    let read = list_page(&server, &agent, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["spend"]["total"]["amount"], 420.0);
    assert_eq!(read["spend"]["figures"].as_array().unwrap().len(), 1);
    assert_eq!(read["health"]["reason"], "Spend 105% of budget");
    server.stop().await;
}

#[tokio::test]
async fn task_spend_records_once_and_requires_a_goal() {
    let (server, person, agent) = setup().await;
    request(&server, &person, Method::POST, GOALS, input()).await;
    let task: Value = request(
        &server,
        &agent,
        Method::POST,
        "/v1/namespaces/team/spaces/team/tasks",
        json!({"title":"Draft launch", "goal":"G-1"}),
    )
    .await
    .json()
    .await
    .unwrap();
    let path = format!(
        "/v1/namespaces/team/spaces/team/tasks/{}",
        task["task_id"].as_str().unwrap()
    );
    for (suffix, payload) in [
        (
            "checkpoints",
            json!({"headline":"Draft ready", "spend":{"amount":10,"unit":"usd","basis":"metered","as_of":"2026-01-01T00:00:00Z"}}),
        ),
        (
            "finish",
            json!({"state":"done", "result":{"headline":"Launch shipped"},"spend":{"amount":25,"unit":"usd","basis":"metered","as_of":"2026-01-02T00:00:00Z"}}),
        ),
    ] {
        let key = Uuid::now_v7().to_string();
        let route = format!("{path}/{suffix}");
        let first = send(
            &server,
            &agent,
            (Method::POST, &route, &key),
            payload.clone(),
        )
        .await;
        assert!(first.status().is_success());
        let first: Value = first.json().await.unwrap();
        let again = send(&server, &agent, (Method::POST, &route, &key), payload).await;
        let again: Value = again.json().await.unwrap();
        assert_eq!(again["task_id"], first["task_id"]);
        assert_eq!(again["checkpoint"], first["checkpoint"]);
        assert_eq!(again["result_version"], first["result_version"]);
    }
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["spend"]["other_units"][0]["amount"], 25.0);
    assert_eq!(read["spend"]["figures"].as_array().unwrap().len(), 1);
    let unfiled = create(&server, &agent, "team", "Unfiled work").await;
    let checkpoint = format!(
        "/v1/namespaces/team/spaces/team/tasks/{}/checkpoints",
        unfiled["task_id"].as_str().unwrap()
    );
    let refused = request(&server, &agent, Method::POST, &checkpoint,
        json!({"headline":"No goal", "spend":{"amount":1,"unit":"usd","basis":"metered","as_of":"2026-01-01T00:00:00Z"}})).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let refused: Value = refused.json().await.unwrap();
    assert_eq!(refused["errors"][0]["field"], "spend");
    server.stop().await;
}

#[tokio::test]
async fn released_pursuit_returns_catalog_reason_after_sponsor_becomes_viewer() {
    let (server, person, _) = setup().await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let response = request(&server, &person, Method::POST, GOALS, input()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    space_member(&server, &person, Method::PATCH, "viewer").await;
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["released"]["reason"], "bob became a Viewer of Team");
    assert_eq!(read["released"]["reason_code"], "work_end.became_viewer");
    assert_eq!(
        read["released"]["reason_values"],
        json!({"name":"bob","space":"Team"})
    );
    server.stop().await;
}

#[tokio::test]
async fn goal_change_answers_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap();
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let proposed = request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-1/changes"),
        json!({"version":1,"title":"Small launch","rationale":"Keep the release focused"}),
    )
    .await;
    let status = proposed.status();
    let words = proposed.text().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{words}");
    let proposed: Value = serde_json::from_str(&words).unwrap();
    assert_eq!(proposed["terms"]["version"], 1);
    let web = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(web, mcp);
    let key = web["waiting"][0]["request"]["key"].as_str().unwrap();
    let approved = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/approve"),
        json!({"request":key,"version":1}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let saved: Value = approved.json().await.unwrap();
    assert_eq!(saved["terms"]["version"], 2);
    let other = create_space(&server, &person, "Other").await;
    join_agent_in_space(&server, &person, &agent, "other", "Research agent").await;
    call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id": other["id"]}),
    )
    .await;
    let pending = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":2,"title":"Partner launch","rationale":"Name its audience"})).await;
    assert_eq!(pending["outcome"], "done", "{pending}");
    assert_eq!(pending["terms"]["version"], 2);
    assert_eq!(pending["changes_waiting"], "1 change waiting");
    assert_eq!(pending["space_context"]["space_id"], goal["space"]["id"]);
    server.stop().await;
}

#[tokio::test]
async fn confirmation_preview_lists_unbudgeted_spend_totals_once() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-1/spend-reports"),
        json!({"amount":12,"unit":"usd","basis":"metered","as_of":"2026-01-01T00:00:00Z"}),
    )
    .await
    .error_for_status()
    .unwrap();
    let preview = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/confirm"),
        json!({}),
    )
    .await;
    let problem: Value = preview.json().await.unwrap();
    let lines = problem["preview"][0]["spend"].as_array().unwrap();
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.as_str() == Some("$12"))
            .count(),
        1,
        "{lines:?}"
    );
    server.stop().await;
}

#[tokio::test]
async fn due_update_notice_repeats_in_mcp_answers_until_an_update_is_posted() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    seed_due_update(&server, goal["id"].as_str().unwrap()).await;
    for _ in 0..2 {
        let answer = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
        assert!(
            answer["updates_due"][0]["words"]
                .as_str()
                .unwrap()
                .starts_with("G-1's update is due ")
        );
    }
    seed_missing_update(&server, goal["id"].as_str().unwrap()).await;
    let due = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(due["updates_due"][0]["goal_id"], goal["id"]);
    let updated = call(
        &server,
        &agent,
        "add_goal_update",
        json!({"goal_id":goal["id"],"headline":"Review ready","health":"on_track"}),
    )
    .await;
    assert!(updated["updates_due"].is_null());
    let read = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert!(read["updates_due"].is_null());
    server.stop().await;
}

async fn seed_missing_update(server: &Server, goal: &str) {
    use chrono::SubsecRound;
    use sea_orm::{
        ConnectionTrait,
        sea_query::{Alias, Expr, ExprTrait, Query},
    };
    let db = server.open_database().await;
    let update = Query::update()
        .table(Alias::new("space_goal_period"))
        .value(Alias::new("outcome"), "missing")
        .value(
            Alias::new("ended_at"),
            chrono::Utc::now().trunc_subsecs(3).fixed_offset(),
        )
        .and_where(Expr::col(Alias::new("goal_id")).eq(Uuid::parse_str(goal).unwrap()))
        .to_owned();
    db.execute(&update).await.unwrap();
    db.close().await.unwrap();
}

async fn seed_due_update(server: &Server, goal: &str) {
    use sea_orm::{
        ConnectionTrait,
        sea_query::{Alias, Expr, ExprTrait, Query},
    };
    let db = server.open_database().await;
    let now = chrono::Utc::now();
    let started = (now - chrono::Duration::days(8)).fixed_offset();
    let update = Query::update()
        .table(Alias::new("space_goal_period"))
        .value(Alias::new("starts_at"), started)
        .value(
            Alias::new("due_at"),
            (now - chrono::Duration::days(1)).fixed_offset(),
        )
        .value(
            Alias::new("missing_at"),
            (now + chrono::Duration::days(365)).fixed_offset(),
        )
        .and_where(Expr::col(Alias::new("goal_id")).eq(Uuid::parse_str(goal).unwrap()))
        .to_owned();
    db.execute(&update).await.unwrap();
    let schedule = Query::update()
        .table(Alias::new("space_goal"))
        .value(Alias::new("active_since"), started)
        .value(
            Alias::new("health_due_at"),
            Option::<chrono::DateTime<chrono::FixedOffset>>::None,
        )
        .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(goal).unwrap()))
        .to_owned();
    db.execute(&schedule).await.unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn finding_keeps_stored_unit_after_limit_is_lowered() {
    let (server, person, agent) = setup().await;
    let unit = "x".repeat(32);
    let mut terms = input();
    terms["checks"] = json!([{"kind":"target", "target": {
        "name":"Latency", "unit":unit, "direction":"at_most", "baseline":180.0, "target":120.0
    }}]);
    let response = request(&server, &person, Method::POST, GOALS, terms).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["texts"]["advanced"]["unit"] = json!(8);
    })
    .await;
    let recorded = call(
        &server,
        &agent,
        "add_finding",
        json!({
            "goal_id":goal["id"], "check_id":goal["terms"]["checks"][0]["id"],
            "reading":{"value":118.0,"unit":unit}, "evidence":"https://ci.example.com/runs/1"
        }),
    )
    .await;
    assert_eq!(recorded["outcome"], "done", "{recorded}");
    assert_eq!(recorded["check"]["state"], "claimed_pass");
    let stored = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(stored["terms"]["checks"][0]["target"]["unit"], unit);
    server.stop().await;
}

#[tokio::test]
async fn bind_goal_reuses_stored_mode_after_title_length_is_lowered() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let mode = "x".repeat(200);
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    call(
        &server,
        &agent,
        "bind_goal",
        json!({"goal_id":goal["id"],"goal_mode":mode}),
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["texts"]["title"] = json!(20);
    })
    .await;
    let rebound = call(
        &server,
        &agent,
        "bind_goal",
        json!({"goal_id":goal["id"],"goal_mode":mode}),
    )
    .await;
    assert_eq!(rebound["outcome"], "done");
    let refused = call_error(
        &server,
        &agent,
        "bind_goal",
        json!({"goal_id":goal["id"],"goal_mode":"x".repeat(21)}),
    )
    .await;
    let detail = refused["errors"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("21") && detail.contains("20"), "{refused}");
    server.stop().await;
}

#[tokio::test]
async fn spend_keeps_budget_unit_after_limit_is_lowered() {
    let (server, person, agent) = setup().await;
    let mut terms = input();
    terms["budget"] = json!({"amount":400,"unit":"X".repeat(32)});
    let response = request(&server, &person, Method::POST, GOALS, terms).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["texts"]["advanced"]["unit"] = json!(8);
    })
    .await;
    let mut arguments = json!({"goal_id":goal["id"],"amount":100,"unit":"x".repeat(32),
        "basis":"metered","as_of":"2026-01-01T00:00:00Z"});
    let reported = call(&server, &agent, "add_spend_report", arguments.clone()).await;
    assert_eq!(reported["outcome"], "done", "{reported}");
    let stored = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(stored["spend"]["total"]["amount"], 100.0);
    arguments["unit"] = json!("y".repeat(9));
    let refused = call_error(&server, &agent, "add_spend_report", arguments).await;
    let detail = refused["errors"][0]["detail"].as_str().unwrap();
    assert!(detail.contains('9') && detail.contains('8'), "{refused}");
    server.stop().await;
}

#[tokio::test]
async fn finding_inline_file_returns_attached_to_in_web_and_mcp_and_remove_preview() {
    use base64::Engine;
    use base64::prelude::BASE64_STANDARD;
    let (server, person, agent) = setup().await;
    let created = request(&server, &person, Method::POST, GOALS, input()).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let payload = vec![b'A'; 200 * 1024];
    let body = json!({
        "verdict": "pass",
        "wording_version": 1,
        "file": {
            "name": "sign-off.txt",
            "content": BASE64_STANDARD.encode(&payload),
            "encoding": "base64",
        }
    });
    let findings = format!("{GOALS}/G-1/checks/C-1/findings");
    let response = request(&server, &person, Method::POST, &findings, body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let recorded: Value = response.json().await.unwrap();
    assert_eq!(recorded["check"]["state"], "passed");
    let file_id = recorded["finding"]["evidence"]["file"]["id"]
        .as_str()
        .unwrap();
    let file_key = recorded["finding"]["evidence"]["file"]["key"]
        .as_str()
        .unwrap();

    let file_path = format!("{}/files/{file_key}", GOALS.trim_end_matches("/goals"));
    let detail = list_page(&server, &person, &file_path, &[]).await;
    assert!(detail["task"].is_null());
    assert_eq!(detail["attached_to"]["kind"], "check");
    assert_eq!(detail["attached_to"]["goal"]["key"], "G-1");
    assert_eq!(detail["attached_to"]["check"]["key"], "C-1");

    let mcp_file = call(&server, &agent, "get_file", json!({"file_id": file_id})).await;
    assert!(mcp_file["task"].is_null());
    assert_eq!(mcp_file["attached_to"]["kind"], "check");
    assert_eq!(mcp_file["attached_to"]["goal"]["key"], "G-1");

    let preview_resp = request(&server, &person, Method::DELETE, &file_path, json!({})).await;
    assert_eq!(preview_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let preview: Value = preview_resp.json().await.unwrap();
    assert_eq!(preview["preview"].as_array().unwrap().len(), 2);

    let removed_resp = request(
        &server,
        &person,
        Method::DELETE,
        &file_path,
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(removed_resp.status(), StatusCode::OK);
    let removed: Value = removed_resp.json().await.unwrap();
    assert_eq!(removed["tombstone_code"], "file_gone.removed");
    assert!(removed["namespace_id"].is_string());
    let read_goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let ev_file = &read_goal["checks"][0]["findings"][0]["evidence"]["file"];
    assert!(ev_file["short_link"].is_null());
    assert!(ev_file["removed"].as_str().unwrap().contains("removed by"));
    server.stop().await;
}

#[tokio::test]
async fn stale_goal_change_withdrawal_is_refused() {
    let (server, person, agent) = setup().await;
    request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{GOALS}/G-1");
    let goal = list_page(&server, &person, &path, &[]).await;
    let proposed = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"title":"Small launch","rationale":"Keep the launch focused"})).await;
    let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    request(
        &server,
        &person,
        Method::PATCH,
        &path,
        json!({"version":1,"cadence":"monthly"}),
    )
    .await
    .error_for_status()
    .unwrap();
    let request_path = format!("/v1/namespaces/team/spaces/team/requests/{key}");
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{request_path}/withdraw"),
        json!({}),
    )
    .await;
    assert_problem(response, StatusCode::CONFLICT, "request.already_stale").await;
    let saved = list_page(&server, &person, &request_path, &[]).await;
    assert_eq!(saved["status"], "stale");
    server.stop().await;
}

#[tokio::test]
async fn mcp_goal_change_clears_budget_constraints_and_evidence() {
    let (server, person, agent) = setup().await;
    let mut terms = input();
    terms["budget"] = json!({"amount":400,"unit":"USD"});
    terms["constraints"] = json!("Keep the launch small");
    terms["checks"][0]["evidence_needed"] = json!("Attach a report");
    request(&server, &person, Method::POST, GOALS, terms)
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{GOALS}/G-1");
    let goal = list_page(&server, &person, &path, &[]).await;
    let proposed = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"rationale":"Remove the optional limits", "budget":null,"constraints":null,"checks":[{"check":"C-1","evidence_needed":null}]})).await;
    let key = &proposed["waiting"][0]["request"]["key"];
    request(
        &server,
        &person,
        Method::POST,
        &format!("{path}/approve"),
        json!({"request":key,"version":1}),
    )
    .await
    .error_for_status()
    .unwrap();
    let saved = list_page(&server, &person, &path, &[]).await;
    assert!(saved["terms"]["budget"].is_null(), "{saved}");
    assert!(saved["terms"]["constraints"].is_null(), "{saved}");
    assert!(
        saved["terms"]["checks"][0]["evidence_needed"].is_null(),
        "{saved}"
    );
    server.stop().await;
}

#[tokio::test]
async fn goal_updates_repeat_the_original_answer_after_more_work() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let path = format!("{GOALS}/G-1/updates");
    let key = Uuid::now_v7().to_string();
    let body = json!({"headline":"Release ready", "health":"on_track", "done":true});
    let response = send(&server, &agent, (Method::POST, &path, &key), body.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let first: Value = response.json().await.unwrap();
    call(
        &server,
        &agent,
        "add_round",
        json!({"goal_id":goal["id"], "headline":"Follow-up review"}),
    )
    .await;
    let again = send(&server, &agent, (Method::POST, &path, &key), body).await;
    assert_eq!(again.json::<Value>().await.unwrap(), first);
    let mcp_key = Uuid::now_v7().to_string();
    let args = json!({"goal_id":goal["id"], "headline":"Follow-up complete", "health":"off_track", "idempotency_key":mcp_key});
    let mcp = call(&server, &agent, "add_goal_update", args.clone()).await;
    let repeat = call(&server, &agent, "add_goal_update", args).await;
    assert_eq!(mcp, repeat);
    assert_eq!(first["counts"]["rounds"], 0);
    for field in ["outcome", "period", "fired", "next_update_due"] {
        assert_eq!(mcp[field], first[field]);
    }
    assert_eq!(mcp["counts"]["rounds"], 1);
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "active");
    assert_eq!(read["latest_update"]["headline"], "Follow-up complete");
    assert_eq!(read["health"]["health"], "off_track");
    server.stop().await;
}

#[tokio::test]
async fn reversing_goal_change_cannot_remove_the_last_check() {
    let (server, person, agent) = setup().await;
    let juno = setup_juno_relay(&server, &person).await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let proposed = call(
        &server,
        &agent,
        "propose_goal_change",
        json!({
            "goal_id":goal["id"],"version":1,"rationale":"Add a release check",
            "checks":[{"wording":{"parts":[{"quoted":"The export opens"}]}}]
        }),
    )
    .await;
    let req_id = proposed["waiting"][0]["request"]["id"].as_str().unwrap();
    call(
        &server,
        &juno,
        "approve_goal",
        json!({"goal_id":goal["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    request(
        &server,
        &person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        json!({"version":2,"remove":["C-1"]}),
    )
    .await
    .error_for_status()
    .unwrap();
    take_back_proposal_via_agent(&server, &person, &juno, req_id).await;
    let path = format!("{GOALS}/G-1");
    let current = list_page(&server, &person, &path, &[]).await;
    let reversal = &current["waiting"][0]["request"]["key"];
    let refused = request(
        &server,
        &person,
        Method::POST,
        &format!("{path}/approve"),
        json!({"version":1,"request":reversal}),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem: Value = refused.json().await.unwrap();
    assert_eq!(problem["code"], "validation.failed");
    let kept = list_page(&server, &person, &path, &[]).await;
    assert_eq!(kept["terms"]["version"], 3);
    assert_eq!(kept["terms"]["checks"].as_array().unwrap().len(), 1);
    assert_eq!(kept["waiting"], current["waiting"]);
    server.stop().await;
}

#[tokio::test]
async fn reversing_goal_change_restores_check_requirements_together() {
    let (server, person, agent) = setup().await;
    let juno = setup_juno_relay(&server, &person).await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let mut terms = input();
    terms["checks"][0]["kind"] = json!("judgment");
    let goal: Value = request(&server, &person, Method::POST, GOALS, terms)
        .await
        .json()
        .await
        .unwrap();
    let original = goal["terms"]["checks"][0]["decider"].clone();
    let proposed: Value = request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-1/changes"),
        json!({"version":1,"rationale":"Bob decides","checks":[{"check":"C-1","decider":"bob"}]}),
    )
    .await
    .error_for_status()
    .unwrap()
    .json()
    .await
    .unwrap();
    let req_id = proposed["waiting"][0]["request"]["id"].as_str().unwrap();
    call(
        &server,
        &juno,
        "approve_goal",
        json!({"goal_id":goal["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    request(
        &server,
        &person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        json!({"version":2,"checks":[{"check":"C-1","kind":"pass_fail"}]}),
    )
    .await
    .error_for_status()
    .unwrap();
    take_back_proposal_via_agent(&server, &person, &juno, req_id).await;
    let current = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/approve"),
        json!({"version":1,"request":current["waiting"][0]["request"]["key"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let saved = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(saved["terms"]["checks"][0]["kind"], "judgment");
    assert_eq!(saved["terms"]["checks"][0]["decider"], original);
    server.stop().await;
}

#[tokio::test]
async fn reversing_goal_change_restores_budget_together() {
    let (server, person, agent) = setup().await;
    let juno = setup_juno_relay(&server, &person).await;
    let mut terms = input();
    terms["budget"] = json!({"amount":400,"unit":"USD"});
    let goal: Value = request(&server, &person, Method::POST, GOALS, terms)
        .await
        .json()
        .await
        .unwrap();
    let original = goal["terms"]["budget"].clone();
    let proposed = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"rationale":"Reduce spend","budget":{"amount":200,"unit":"USD"}})).await;
    let req_id = proposed["waiting"][0]["request"]["id"].as_str().unwrap();
    call(
        &server,
        &juno,
        "approve_goal",
        json!({"goal_id":goal["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    request(
        &server,
        &person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        json!({"version":2,"budget":null}),
    )
    .await
    .error_for_status()
    .unwrap();
    take_back_proposal_via_agent(&server, &person, &juno, req_id).await;
    let current = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let key = current["waiting"][0]["request"]["key"].as_str().unwrap();
    let detail = list_page(
        &server,
        &person,
        &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
        &[],
    )
    .await;
    assert_eq!(
        detail["words"]["proposals"][0]["goal"]["terms"]["budget"],
        original
    );
    approve_via_http(&server, &person, "G-1", 1).await;
    let saved = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(saved["terms"]["budget"], original);
    server.stop().await;
}

#[tokio::test]
async fn goal_change_preview_uses_draft_budget() {
    let (server, person, agent) = setup().await;
    for (budget, words) in [
        (
            json!({"amount":200,"unit":"USD"}),
            "$200 budget · nothing reported",
        ),
        (
            json!({"amount":200,"unit":"EUR"}),
            "200 EUR budget · nothing reported",
        ),
        (Value::Null, "Nothing reported yet"),
    ] {
        let mut terms = input();
        terms["budget"] = json!({"amount":400,"unit":"USD"});
        let goal: Value = request(&server, &person, Method::POST, GOALS, terms)
            .await
            .json()
            .await
            .unwrap();
        let proposed = call(
            &server,
            &agent,
            "propose_goal_change",
            json!({"goal_id":goal["id"],"version":1,"rationale":"Adjust budget","budget":budget}),
        )
        .await;
        let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
        let detail = list_page(
            &server,
            &person,
            &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
            &[],
        )
        .await;
        let preview = &detail["words"]["proposals"][0]["goal"];
        assert_eq!(
            preview["terms"]["budget"]["amount"].as_f64(),
            budget["amount"].as_f64()
        );
        assert_eq!(preview["terms"]["budget"]["unit"], budget["unit"]);
        assert_eq!(preview["spend"]["budget"], preview["terms"]["budget"]);
        assert_eq!(preview["spend"]["words"], words);
    }
    server.stop().await;
}

#[tokio::test]
async fn goal_change_preview_counts_draft_checks() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    post_finding(&server, &person, "G-1", "pass", "Release verified").await;
    let proposed = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"rationale":"Add export check","checks":[{"wording":{"parts":[{"quoted":"Export opens"}]}}]})).await;
    let waiting = proposed["waiting"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "proposal")
        .unwrap();
    let key = waiting["request"]["key"].as_str().unwrap();
    let detail = list_page(
        &server,
        &person,
        &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
        &[],
    )
    .await;
    let preview = &detail["words"]["proposals"][0]["goal"];
    assert_eq!(preview["terms"]["checks"].as_array().unwrap().len(), 2);
    assert_eq!(preview["terms"]["checks"][0]["state"], "passed");
    assert_eq!(preview["checks_passed"], "Checks 1 of 2");
    server.stop().await;
}

#[tokio::test]
async fn goal_change_generated_target_words_are_inferred() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let target =
        json!({"name":"Load time","unit":"ms","direction":"at_most","baseline":180,"target":120});
    let proposed = call(&server, &agent, "propose_goal_change", json!({
        "goal_id":goal["id"],"version":1,"rationale":"Measure release performance",
        "checks":[{"kind":"target","target":target}, {"kind":"target","target":target,"wording":{"parts":[{"quoted":"Load is fast"}]}}]
    })).await;
    let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    let detail = list_page(
        &server,
        &person,
        &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
        &[],
    )
    .await;
    let checks = &detail["words"]["proposals"][0]["goal"]["terms"]["checks"];
    let inferred = checks[1]["wording"].clone();
    assert!(inferred["parts"][0]["inferred"].is_string(), "{inferred}");
    assert!(inferred["parts"][0].get("by").is_none());
    assert_eq!(checks[0]["wording"], goal["terms"]["checks"][0]["wording"]);
    assert_eq!(checks[2]["wording"]["parts"][0]["quoted"], "Load is fast");
    approve_via_http(&server, &person, "G-1", 1).await;
    let saved = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(saved["terms"]["checks"][1]["wording"], inferred);
    let mut target = target;
    target["target"] = json!(100);
    let proposed = call(
        &server,
        &agent,
        "propose_goal_change",
        json!({
            "goal_id":goal["id"],"version":2,"rationale":"Tighten performance",
            "checks":[{"check":"C-2","target":target}]
        }),
    )
    .await;
    let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    let detail = list_page(
        &server,
        &person,
        &format!("/v1/namespaces/team/spaces/team/requests/{key}"),
        &[],
    )
    .await;
    let wording = &detail["words"]["proposals"][0]["goal"]["terms"]["checks"][1]["wording"];
    assert!(wording["parts"][0]["inferred"].is_string(), "{wording}");
    assert_ne!(*wording, inferred);
    server.stop().await;
}

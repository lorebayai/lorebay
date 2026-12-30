use crate::requests::person_requests::arrivals::connect_shared_agent;
mod confirmation;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    call_error, create_space, list_page, login, mcp_call, request,
};
use crate::idempotency::send;

use crate::tasks::helpers::{create, setup, setup_on, space_member};

const GOALS: &str = "/v1/namespaces/team/spaces/team/goals";

async fn without_achievement_requests() -> Server {
    Server::configured(|config| config["release"]["achievement_requests"] = json!(false)).await
}

fn input() -> Value {
    json!({"title":"Launch plan", "outcome":"The team can use the release", "checks":[{"wording":"The release is usable"}], "due":"2099-12-31"})
}

#[tokio::test]
async fn standing_goals_repeat_and_convert_through_web_api() {
    let (server, person, agent) = setup().await;
    let mut repeating = input();
    repeating.as_object_mut().unwrap().remove("due");
    repeating["period"] = json!("week");
    let response = request(&server, &person, Method::POST, GOALS, repeating).await;
    let status = response.status();
    let created: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "standing");
    let listed = list_page(&server, &agent, GOALS, &[("view", "repeating")]).await;
    assert_eq!(listed["items"][0]["id"], created["id"]);
    request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-2/make-standing"),
        json!({"period":"day"}),
    )
    .await;
    let status = response.status();
    let converted: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{converted}");
    assert_eq!(converted["standing"]["period"], "day");
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":converted["id"]}),
    )
    .await;
    call(&server, &agent, "add_spend_report", json!({"goal_id":converted["id"], "amount":5, "unit":"usd", "basis":"estimated", "as_of":"2026-01-01T00:00:00Z", "period":1, "period_amount":5})).await;
    let read = call(
        &server,
        &agent,
        "get_goal",
        json!({"goal_id":converted["id"]}),
    )
    .await;
    assert_eq!(
        read["spend"]["other_units"][0]["amount"].as_f64(),
        Some(5.0)
    );
    server.stop().await;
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
    let by_key = call_error(&server, &agent, "get_goal", json!({"goal_id":"G-1"})).await;
    assert_eq!(by_key["code"], "validation.failed");
    assert_eq!(by_key["errors"][0]["field"], "goal_id");
    let said = by_key["errors"][0]["detail"].as_str().unwrap();
    assert!(
        said.contains("a goal's key") && said.contains("list_goals"),
        "{said}"
    );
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
    assert_shared_goal_read(&server, &person, &goal).await;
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
async fn add_spend_report_takes_fraction_and_refuses_negative_amount() {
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
    let report = |amount: f64| json!({"goal_id":goal["id"], "amount":amount, "unit":"usd", "basis":"metered", "as_of":"2026-01-01T00:00:00Z"});
    call(&server, &agent, "add_spend_report", report(12.5)).await;
    let refused = call_error(&server, &agent, "add_spend_report", report(-1.0)).await;
    assert_eq!(refused["errors"][0]["field"], "amount");
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["spend"]["other_units"][0]["amount"], 12.5);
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

async fn assert_shared_goal_read(server: &Server, person: &Value, goal: &Value) {
    let shared = connect_shared_agent(server, person).await;
    let web = list_page(server, &shared, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(server, &shared, "get_goal", json!({"goal_id":goal["id"]})).await;
    assert_eq!(web["proposed"], mcp["proposed"]);
    assert!(
        web["proposed"]["address"]
            .as_str()
            .unwrap()
            .ends_with(goal["proposed"]["request"]["id"].as_str().unwrap())
    );
}

#[tokio::test]
async fn goal_history_reads_chapters_through_web_api_and_mcp() {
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
    call(
        &server,
        &agent,
        "add_round",
        json!({"goal_id":goal["id"],"headline":"Drafting launch email"}),
    )
    .await;
    let response = request(
        &server,
        &agent,
        Method::GET,
        &format!("{GOALS}/G-1/history"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let web: Value = response.json().await.unwrap();
    let mcp = call(
        &server,
        &agent,
        "get_goal_history",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    assert_eq!(web, mcp);
    assert_eq!(web["items"][0]["number"], 1);
    assert_eq!(web["items"][0]["name"], "Drafting launch email");
    assert!(
        web["items"][0]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "round")
    );
    let hidden = call_error(
        &server,
        &agent,
        "get_goal_history",
        json!({"goal_id":Uuid::now_v7(), "chapter":[], "limit":false, "cursor":7}),
    )
    .await;
    assert_eq!(hidden["code"], "not_found.generic");
    server.stop().await;
}

#[tokio::test]
async fn goal_change_answers_the_same_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    let mut terms = input();
    terms["budget"] = json!({"amount":400,"unit":"USD"});
    terms["constraints"] = json!("Keep the launch small");
    terms["checks"][0]["evidence_needed"] = json!("Attach a report");
    request(&server, &person, Method::POST, GOALS, terms)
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
    let pending = call(&server, &agent, "propose_goal_change", json!({"goal_id":goal["id"],"version":2,"title":"Partner launch","rationale":"Remove optional limits","budget":null,"constraints":null,"checks":[{"check":"C-1","evidence_needed":null}]})).await;
    assert_eq!(pending["outcome"], "done", "{pending}");
    let approved = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/approve"),
        json!({"request":pending["waiting"][0]["request"]["key"],"version":1}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let saved: Value = approved.json().await.unwrap();
    assert!(saved["terms"]["budget"].is_null());
    assert!(saved["terms"]["constraints"].is_null());
    assert!(saved["terms"]["checks"][0]["evidence_needed"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn missing_goal_plan_admits_max_blockers_with_short_texts() {
    let configured = Server::executable_configured(None, |config| {
        config["texts"]["title"] = json!(20);
        config["texts"]["advanced"]["brief"] = json!(20);
        config["capacity"]["advanced"]["body"]["limit"] = json!("64KiB");
    })
    .await;
    let (server, _, agent) = setup_on(configured).await;
    let blockers = vec![Uuid::now_v7().to_string(); 100];
    let item = json!({"title": "Step", "brief": "Work.", "blocked_by": blockers});
    let body = json!({"base": 0, "reason": "R", "items": vec![item; 200]});
    let response = request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-404/plan/revisions"),
        body,
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn proposal_revision_and_edit_review_reach_web_and_mcp() {
    let (server, person, agent) = setup().await;
    request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap();
    let goal = call(&server, &agent, "propose_goal_change", json!({"goal_id":list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await["id"],"version":1,"title":"Small launch","rationale":"Keep the release focused"})).await;
    let key = &goal["waiting"][0]["request"]["key"];
    let path = format!(
        "/v1/namespaces/team/spaces/team/requests/{}/revisions",
        key.as_str().unwrap()
    );
    refuse_unknown_proposal_fields(&server, &person, key, &path).await;
    let revised = request(
        &server,
        &agent,
        Method::POST,
        &path,
        json!({"title":"Partner launch"}),
    )
    .await;
    let status = revised.status();
    let revised: Value = revised.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{revised}");
    let revised = call(
        &server,
        &agent,
        "revise_request",
        json!({"request_id":goal["waiting"][0]["request"]["id"],"due":"2099-12-30"}),
    )
    .await;
    assert_eq!(&revised["key"], key);
    let review = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/edit-review"),
        json!({"request":key,"version":3,"due":"2099-12-29"}),
    )
    .await;
    let status = review.status();
    let review: Value = review.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{review}");
    assert!(review["edit_hash"].is_string());
    server.stop().await;
}

async fn refuse_unknown_proposal_fields(server: &Server, person: &Value, key: &Value, path: &str) {
    for (route, body) in [
        (
            format!("{GOALS}/G-1/approve"),
            json!({"request":key,"version":1,"deadline":"2099-12-30"}),
        ),
        (
            format!("{GOALS}/G-1/approve"),
            json!({"request":key,"version":1,"gates":{"ad":{"wording":"Ask first","person":"sam"}}}),
        ),
        (
            format!("{GOALS}/G-1/approve"),
            json!({"request":key,"version":1,"gates":{"add":{"wording":"Ask first","person":"sam","typo":1}}}),
        ),
        (
            format!("{GOALS}/G-1/approve"),
            json!({"request":key,"version":1,"gates":{"edit":{"gate":"1","typo":1}}}),
        ),
        (
            format!("{GOALS}/G-1/edit-review"),
            json!({"request":key,"version":1,"deadline":"2099-12-30"}),
        ),
        (
            format!("{GOALS}/G-1/edit-review"),
            json!({"request":key,"version":1,"budget":{"amount":400,"unit":"USD","word":"typo"}}),
        ),
        (
            format!("{GOALS}/G-1/edit-review"),
            json!({"request":key,"version":1,"checks":[{"check":"C-1","wording":"Ready","evidence":"typo"}]}),
        ),
        (
            format!("{GOALS}/G-1/edit-review"),
            json!({"request":key,"version":1,"checks":[{"target":{"name":"Latency","unit":"ms","direction":"at_most","baseline":10,"target":5,"typo":1}}]}),
        ),
        (
            format!("{GOALS}/G-1/changes"),
            json!({"version":1,"rationale":"Keep scope","deadline":"2099-12-30"}),
        ),
        (path.to_owned(), json!({"contents":"typo"})),
    ] {
        let response = request(server, person, Method::POST, &route, body).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{route}");
    }
    let waiting = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(waiting["waiting"][0]["request"]["key"], *key);
}

#[tokio::test]
async fn ownership_offer_and_accept_change_owner_through_web_api_and_mcp() {
    let (server, person, agent) = setup().await;
    space_member(&server, &person, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Partner agent").await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let offered = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/offer"),
        json!({"to":"bob"}),
    )
    .await;
    assert_eq!(offered.status(), StatusCode::OK);
    let accepted: Value = request(
        &server,
        &bob,
        Method::POST,
        &format!("{GOALS}/G-1/accept"),
        json!({}),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_ne!(accepted["owner"]["id"], goal["owner"]["id"]);
    call(
        &server,
        &bob_agent,
        "offer_goal",
        json!({"goal_id":goal["id"],"to":TEST_USERNAME,"quote":"Ask them to own it again"}),
    )
    .await;
    let back = call(
        &server,
        &agent,
        "accept_goal",
        json!({"goal_id":goal["id"],"quote":"I will own this goal again"}),
    )
    .await;
    assert_eq!(back["owner"]["id"], goal["owner"]["id"]);
    server.stop().await;
}

#[tokio::test]
async fn goal_suggestions_round_read_backs_and_plan_addresses_parity() {
    let (server, person, agent) = setup().await;
    let goal_id = seed_daemon_goal_for_suggestions(&server, &person, &agent).await;

    let sent_mcp = call(
        &server,
        &agent,
        "suggest_goal",
        json!({
            "goal_id": goal_id,
            "words": "Check M1 and D-1",
            "on": [{"record": &goal_id}, {"record": "M1"}, {"record": "D-1"}]
        }),
    )
    .await;
    assert_eq!(sent_mcp["outcome"], "done");
    let s1_id = sent_mcp["id"].as_str().unwrap();

    let sent_http_resp = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/suggestions"),
        json!({"words": "Also verify C-1"}),
    )
    .await;
    assert_eq!(sent_http_resp.status(), StatusCode::CREATED);
    let s2: Value = sent_http_resp.json().await.unwrap();
    let s2_id = s2["id"].as_str().unwrap();

    let arrived = call(&server, &agent, "list_arrivals", json!({})).await;
    let keys: Vec<_> = arrived["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "suggestion")
        .map(|item| item["key"].as_str().unwrap())
        .collect();
    // The sending agent already received S-1 with suggest_goal's response.
    assert_eq!(keys, ["S-2"]);

    assert_daemon_goal_suggestion_cycle(&server, &person, &agent, &goal_id, (s1_id, s2_id)).await;
    server.stop().await;
}

async fn seed_daemon_goal_for_suggestions(
    server: &Server,
    person: &Value,
    agent: &Value,
) -> String {
    let goal: Value = request(server, person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let goal_id = goal["id"].as_str().unwrap().to_owned();
    let initial = call(server, agent, "get_goal", json!({"goal_id": &goal_id})).await;
    assert_eq!(initial["suggestions"], json!([]));
    let unpursued = call_error(
        server,
        agent,
        "suggest_goal",
        json!({"goal_id": &goal_id, "words": "Check readiness"}),
    )
    .await;
    assert_eq!(unpursued["code"], "goal.state_invalid");
    assert_eq!(
        call(server, agent, "pursue_goal", json!({"goal_id": &goal_id})).await["outcome"],
        "done"
    );
    let plan1 = call(
        server,
        agent,
        "revise_plan",
        json!({
            "goal_id": &goal_id,
            "base": 0,
            "reason": "Initial plan",
            "milestones": [{"name": "Phase 1"}],
            "items": [{"title": "Step 1", "brief": "Run first check", "milestone": "#1"}]
        }),
    )
    .await;
    assert_eq!(plan1["outcome"], "done");
    let r1 = call(
        server,
        agent,
        "add_round",
        json!({"goal_id": &goal_id, "headline": "Round 1", "decisions": [{"choice": "Use cache"}]}),
    )
    .await;
    assert_eq!(r1["outcome"], "done");

    let key_refused = call_error(
        server,
        agent,
        "suggest_goal",
        json!({"goal_id": &goal_id, "words": "Check G-1", "on": [{"record": "G-1"}]}),
    )
    .await;
    assert_eq!(key_refused["code"], "validation.failed");
    goal_id
}

async fn assert_daemon_goal_suggestion_cycle(
    server: &Server,
    person: &Value,
    agent: &Value,
    goal_id: &str,
    (s1_id, s2_id): (&str, &str),
) {
    let r2 = call(
        server,
        agent,
        "add_round",
        json!({
            "goal_id": goal_id,
            "headline": "Read back s1",
            "read_backs": [{"suggestion_id": s1_id, "as": "Check M1 and D-1"}]
        }),
    )
    .await;
    assert_eq!(r2["outcome"], "done");

    let read_back_http = request(
        server,
        agent,
        Method::POST,
        &format!("/v1/namespaces/team/spaces/team/suggestions/{s2_id}/read-back"),
        json!({"as": "Also verify C-1"}),
    )
    .await;
    assert_eq!(read_back_http.status(), StatusCode::OK);

    let corrected_http = request(
        server,
        person,
        Method::POST,
        &format!("/v1/namespaces/team/spaces/team/suggestions/{s2_id}/correct"),
        json!({"words": "Verify C-1 only"}),
    )
    .await;
    assert_eq!(corrected_http.status(), StatusCode::CREATED);

    let plan2 = call(
        server,
        agent,
        "revise_plan",
        json!({
            "goal_id": goal_id,
            "base": 1,
            "reason": "Address s1",
            "addresses": s1_id,
            "items": [{"title": "Updated step", "brief": "Updated"}]
        }),
    )
    .await;
    assert_eq!(plan2["outcome"], "done");

    let web = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    let mcp = call(server, agent, "get_goal", json!({"goal_id": goal_id})).await;
    assert_eq!(web["suggestions"], mcp["suggestions"]);
    assert_eq!(web["suggestions"].as_array().unwrap().len(), 3);
    let label = web["suggestions"][0]["receipts"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["by"]["label"]
        .as_str()
        .unwrap();
    assert!(label.starts_with("Plan changed:"), "{label}");
}

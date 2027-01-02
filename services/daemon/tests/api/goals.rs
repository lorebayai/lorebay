mod confirmation;

use std::time::Duration;

use chrono::Utc;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    call, call_error, create_password_session_ok, grant_org_admin, list_page, login, mcp_call,
    namespace_space_path, request,
};
use crate::idempotency::send;
use crate::live::events;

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
    repeating["budget"] = json!({"amount": 100, "unit": "usd"});
    let response = request(&server, &person, Method::POST, GOALS, repeating).await;
    let status = response.status();
    let created: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["kind"], "standing");
    let listed = list_page(&server, &agent, GOALS, &[("view", "repeating")]).await;
    assert_eq!(listed["items"][0]["id"], created["id"]);
    assert_standing_parity_and_access(&server, &person, &agent, &created).await;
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

fn assert_burn_rate_matches_sentence(goal: &Value) {
    let standing = &goal["standing"];
    assert_eq!(standing["held_count"], 0);
    assert_eq!(standing["settled_count"], 0);
    let percent = standing["burn_rate_percent"].as_i64().unwrap();
    let sentence = standing["burn_rate"].as_str().unwrap();
    assert!(
        sentence.contains(&format!("spend {percent}% of")),
        "{sentence}"
    );
}

async fn assert_standing_parity_and_access(
    server: &Server,
    person: &Value,
    agent: &Value,
    created: &Value,
) {
    let goal_id = created["id"].as_str().unwrap();
    call(server, agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    call(
        server,
        agent,
        "add_spend_report",
        json!({"goal_id": goal_id, "amount": 20, "unit": "usd", "basis": "estimated", "as_of": Utc::now().to_rfc3339(), "period": 1, "period_amount": 20}),
    )
    .await;
    let web_goal = list_page(server, agent, &format!("{GOALS}/G-1"), &[]).await;
    let mcp_goal = call(server, agent, "get_goal", json!({"goal_id": goal_id})).await;
    for field in ["held_count", "settled_count", "periods"] {
        assert_eq!(web_goal["standing"][field], mcp_goal["standing"][field]);
    }
    assert_eq!(web_goal["spend"]["total"], mcp_goal["spend"]["total"]);
    assert_eq!(web_goal["spend"]["budget"], mcp_goal["spend"]["budget"]);
    assert_burn_rate_matches_sentence(&web_goal);
    assert_burn_rate_matches_sentence(&mcp_goal);

    let bob = login(server, "bob").await;
    let bob_agent = authorize_for(server, &bob, "Bob reader").await;
    let denied = request(
        server,
        &bob,
        Method::GET,
        &format!("{GOALS}/G-1"),
        Value::Null,
    )
    .await;
    assert_problem(denied, StatusCode::NOT_FOUND, "not_found.generic").await;
    let denied_outline = request(
        server,
        &bob,
        Method::GET,
        &format!("{GOALS}/G-1/outline"),
        Value::Null,
    )
    .await;
    assert_problem(denied_outline, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_eq!(
        call_error(server, &bob_agent, "get_goal", json!({"goal_id": goal_id})).await["code"],
        "not_found.generic"
    );

    space_member(server, person, Method::POST, "viewer").await;
    let viewer_goal = list_page(server, &bob, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(viewer_goal["standing"]["held_count"], 0);
    assert_eq!(viewer_goal["standing"]["settled_count"], 0);
    assert_eq!(viewer_goal["spend"]["total"], web_goal["spend"]["total"]);
    assert_burn_rate_matches_sentence(&viewer_goal);
    let viewer_outline = list_page(server, &bob, &format!("{GOALS}/G-1/outline"), &[]).await;
    assert_eq!(viewer_outline["chapters"][0]["over_budget"], json!(false));
    assert_eq!(
        viewer_outline["chapters"][0]["spend"][0]["amount"],
        json!(20.0)
    );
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
async fn acknowledgment_reaches_core_through_web_api_and_mcp() {
    let (server, person, agent) = setup_on(
        Server::configured_with_users(
            &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
            |config| config["audit"] = json!(true),
        )
        .await,
    )
    .await;
    grant_org_admin(&server, &person, TEST_USERNAME).await;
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
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let mut stream = events(
        &server,
        &browser,
        &format!("{}/changes", namespace_space_path("team")),
    )
    .await
    .unwrap();
    call(
        &server,
        &agent,
        "block_goal",
        json!({"goal_id":goal["id"],"on":TEST_USERNAME,"needs":"Vendor login"}),
    )
    .await;
    stream.hint("space", "requests").await.unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/ack"),
        json!({"by":"2099-12-30T12:00:00.000Z"}),
    )
    .await;
    let status = response.status();
    let acknowledged: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{acknowledged}");
    assert_eq!(
        acknowledged["waiting"][0]["seen"],
        "Seen · by Dec 30, 12:00 PM UTC"
    );
    stream.hint("space", "requests").await.unwrap();
    let acknowledged = call(&server, &agent, "ack_goal", json!({"goal_id":goal["id"],"by":"2099-12-31T12:00:00Z","quote":"I have seen it and will reply by Friday."})).await;
    assert_eq!(
        acknowledged["waiting"][0]["seen"],
        "Seen · by Dec 31, 12:00 PM UTC"
    );
    assert_ack_audit(&server, &person).await;
    server.stop().await;
}

async fn assert_ack_audit(server: &Server, person: &Value) {
    let audit = timeout(Duration::from_secs(10), async {
        loop {
            let page = list_page(
                server,
                person,
                "/v1/namespaces/team/audit-events",
                &[("kind", "request.acknowledged")],
            )
            .await;
            if page["items"].as_array().unwrap().len() >= 2 {
                break page;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(audit["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn goal_outline_reads_typed_records_through_web_api() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap()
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
        json!({"goal_id":goal["id"], "headline":"Drafting launch email"}),
    )
    .await;
    let response = request(
        &server,
        &agent,
        Method::GET,
        &format!("{GOALS}/G-1/outline"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let outline: Value = response.json().await.unwrap();
    assert_eq!(outline["kind"], "goal");
    assert_eq!(outline["key"], "G-1");
    assert_eq!(outline["chapters"][0]["name"], "Drafting launch email");
    assert_eq!(outline["objects"][0]["kind"], "round");
    for query in ["round=1", "part=1", "revision=x", "text=true&since=x"] {
        let response = request(
            &server,
            &agent,
            Method::GET,
            &format!("{GOALS}/G-1/outline?{query}"),
            Value::Null,
        )
        .await;
        assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn goal_outline_text_matches_mcp_and_defers_arguments() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let pursued = call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let initial_outline = call(
        &server,
        &agent,
        "get_goal_outline",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    assert_eq!(pursued["outline"], initial_outline);
    call(
        &server,
        &agent,
        "add_round",
        json!({"goal_id":goal["id"],"headline":"Drafting launch email"}),
    )
    .await;
    for chapter in [None, Some("1")] {
        let mut query = vec![("text", "true")];
        if let Some(chapter) = chapter {
            query.push(("chapter", chapter));
        }
        let text = list_page(&server, &agent, &format!("{GOALS}/G-1/outline"), &query).await;
        assert!(
            text["text"]
                .as_str()
                .is_some_and(|s| s.contains("Drafting launch email")),
            "{text}"
        );
        let mut args = json!({"goal_id":goal["id"]});
        if chapter.is_some() {
            args["chapter"] = json!(1);
        }
        let mcp = call(&server, &agent, "get_goal_outline", args).await;
        assert_eq!(text, mcp);
    }
    let error = call_error(
        &server,
        &agent,
        "get_goal_outline",
        json!({"goal_id":Uuid::now_v7(), "round":{}, "part":0}),
    )
    .await;
    assert_eq!(error["code"], "not_found.generic");
    assert_standing_outline_parity(&server, &person, &agent).await;
    server.stop().await;
}

async fn assert_standing_outline_parity(server: &Server, person: &Value, agent: &Value) {
    let mut repeating = input();
    repeating.as_object_mut().unwrap().remove("due");
    repeating["period"] = json!("week");
    repeating["budget"] = json!({"amount": 100, "unit": "usd"});
    let g2: Value = request(server, person, Method::POST, GOALS, repeating)
        .await
        .json()
        .await
        .unwrap();
    let g2_id = g2["id"].as_str().unwrap();
    call(server, agent, "pursue_goal", json!({"goal_id": g2_id})).await;
    call(
        server,
        agent,
        "add_spend_report",
        json!({"goal_id": g2_id, "amount": 25, "unit": "usd", "basis": "estimated", "as_of": Utc::now().to_rfc3339(), "period": 1, "period_amount": 25}),
    )
    .await;
    let web_text = list_page(
        server,
        agent,
        &format!("{GOALS}/G-2/outline"),
        &[("text", "true")],
    )
    .await;
    let mcp_text = call(server, agent, "get_goal_outline", json!({"goal_id": g2_id})).await;
    assert_eq!(web_text, mcp_text);
    assert_eq!(
        web_text["chapters"][0]["spend_amounts"],
        json!([{"amount": 25.0, "unit": "usd"}])
    );
    assert_eq!(web_text["chapters"][0]["over_budget"], json!(false));
    assert!(web_text["chapters"][0].get("period_result").is_none());
    let web_typed = list_page(server, agent, &format!("{GOALS}/G-2/outline"), &[]).await;
    assert_eq!(
        web_typed["chapters"][0]["spend"],
        web_text["chapters"][0]["spend_amounts"]
    );
    assert_eq!(web_typed["chapters"][0]["over_budget"], json!(false));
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
async fn goal_suggestions_round_read_backs_and_plan_addresses_parity() {
    let server = Server::configured(|config| config["release"]["short_links"] = json!(false)).await;
    let (server, person, agent) = setup_on(server).await;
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
    let suggestion = arrived["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "suggestion")
        .unwrap();
    assert!(suggestion["short_link"].is_null());
    let words = suggestion["words"].as_str().unwrap();
    assert!(words.contains(&goal_id), "{words}");
    assert!(words.contains(s2_id), "{words}");

    assert_goal_next_reminder(&server, &agent, &goal_id).await;
    assert_daemon_goal_suggestion_cycle(&server, &person, &agent, &goal_id, (s1_id, s2_id)).await;
    server.stop().await;
}

async fn assert_goal_next_reminder(server: &Server, agent: &Value, goal_id: &str) {
    let read = call(server, agent, "get_goal", json!({"goal_id": goal_id})).await;
    let check = &read["terms"]["checks"][0]["id"];
    let round = call(
        server,
        agent,
        "add_round",
        json!({"goal_id": goal_id, "headline": "Check suggestions", "findings": [{"check_id": check, "verdict": "fail", "evidence": "https://ci.example.com/checks/1"}]}),
    )
    .await;
    assert_eq!(round["outcome"], "done");
    let next = round["next"].as_str().unwrap_or_default();
    assert!(
        next.starts_with("S-1 from ") && next.ends_with(" is picked up and not yet read back."),
        "{round}"
    );
    assert_eq!(round["findings"].as_array().unwrap().len(), 1);
    assert!(
        round["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|finding| finding.get("next").is_none())
    );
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

async fn assert_goal_read_back_clears_next(server: &Server, agent: &Value, goal_id: &str) {
    let round = call(
        server,
        agent,
        "add_round",
        json!({"goal_id": goal_id, "headline": "Suggestions read back"}),
    )
    .await;
    assert_eq!(round["outcome"], "done");
    assert!(round.get("next").is_none(), "{round}");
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
    assert_goal_read_back_clears_next(server, agent, goal_id).await;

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

#[tokio::test]
async fn check_linked_questions_and_approvals_appear_on_requests_and_goal_waits() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(
        &server,
        &person,
        Method::POST,
        GOALS,
        json!({
            "title": "Launch plan",
            "outcome": "The team can use the release",
            "checks": [{"wording": "The release is usable"}],
            "gates": [{"wording": "Approve deploy", "person": TEST_USERNAME}],
            "due": "2099-12-31"
        }),
    )
    .await
    .json()
    .await
    .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let check_id = goal["terms"]["checks"][0]["id"].as_str().unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    assert_question_check_requires_goal_task(&server, &agent, check_id).await;
    let (q, a) = ask_check_linked_requests(&server, &agent, goal_id, check_id).await;
    assert_check_linked_reads(&server, &person, (&q["id"], &a["id"]), check_id).await;
    server.stop().await;
}

async fn assert_question_check_requires_goal_task(server: &Server, agent: &Value, check_id: &str) {
    let standalone = create(server, agent, "team", "Standalone task").await;
    for extra in [json!({}), json!({"task_id": standalone["task_id"]})] {
        let mut args =
            json!({"space_id": server.space_id(), "question": "Which host?", "check_id": check_id});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        let err = call_error(server, agent, "ask_question", args).await;
        assert_eq!(err["code"], "validation.failed", "{err}");
    }
}

async fn ask_check_linked_requests(
    server: &Server,
    agent: &Value,
    goal_id: &str,
    check_id: &str,
) -> (Value, Value) {
    let task = call(
        server,
        agent,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Verify release", "goal_id": goal_id}),
    )
    .await;
    let q = call(
        server,
        agent,
        "ask_question",
        json!({"task_id": task["task_id"], "question": "Which deploy window?", "check_id": check_id}),
    )
    .await;
    let a = call(
        server,
        agent,
        "ask_approval",
        json!({
            "goal_id": goal_id,
            "gate": "1",
            "check_id": check_id,
            "action": "Deploy release",
            "values": [{"name": "Env", "value": "prod"}]
        }),
    )
    .await;
    (q, a)
}

async fn assert_check_linked_reads(
    server: &Server,
    person: &Value,
    (q_id, a_id): (&Value, &Value),
    check_id: &str,
) {
    for id in [q_id, a_id] {
        let path = format!(
            "/v1/namespaces/team/spaces/team/requests/{}",
            id.as_str().unwrap()
        );
        let full = list_page(server, person, &path, &[]).await;
        assert_eq!(full["check_id"], check_id, "{full}");
    }
    for read in [
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await["waiting"].clone(),
        list_page(server, person, GOALS, &[]).await["items"][0]["waiting"].clone(),
    ] {
        let waits = read.as_array().unwrap();
        assert_eq!(waits.len(), 2, "{waits:?}");
        assert!(
            waits
                .iter()
                .any(|w| w["request"]["id"] == *q_id && w["check_id"] == check_id)
        );
        assert!(
            waits
                .iter()
                .any(|w| w["request"]["id"] == *a_id && w["check_id"] == check_id)
        );
    }
}

#[tokio::test]
async fn historical_update_counts_and_not_yet_follow_through() {
    let (server, person, agent) = setup().await;
    let goal: Value = request(
        &server,
        &person,
        Method::POST,
        GOALS,
        json!({
            "title": "Launch plan",
            "outcome": "The release is verified",
            "checks": [{"wording": "C1 works"}, {"wording": "C2 works"}],
            "due": "2099-12-31"
        }),
    )
    .await
    .json()
    .await
    .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let c2_id = goal["terms"]["checks"][1]["id"].as_str().unwrap();
    let pursued = call(&server, &agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    let agent_id = pursued["pursuer"]["agent"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    record_two_historical_updates(&server, &person, &agent, goal_id).await;
    assert_historical_update_counts(&server, &person).await;
    assert_not_yet_follow_through_flow(&server, &person, &agent, (goal_id, c2_id, &agent_id)).await;
    server.stop().await;
}

async fn post_check_pass(server: &Server, person: &Value, key: &str, wording: i64, ev: &str) {
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/G-1/checks/{key}/findings"),
        json!({"verdict": "pass", "evidence": ev, "wording_version": wording}),
    )
    .await
    .error_for_status()
    .unwrap();
}

async fn record_two_historical_updates(
    server: &Server,
    person: &Value,
    agent: &Value,
    goal_id: &str,
) {
    post_check_pass(server, person, "C-1", 1, "https://ci.example.com/runs/1").await;
    call(
        server,
        agent,
        "add_goal_update",
        json!({"goal_id": goal_id, "headline": "First check passes", "health": "on_track"}),
    )
    .await;
    let r1 = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(r1["latest_update"]["checks_passed"], 1);
    assert_eq!(r1["latest_update"]["checks_total"], 2);
    request(
        server,
        person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        json!({"version": 1, "checks": [{"wording": "C3 works"}]}),
    )
    .await
    .error_for_status()
    .unwrap();
    post_check_pass(server, person, "C-2", 1, "https://ci.example.com/runs/2").await;
    call(
        server,
        agent,
        "add_goal_update",
        json!({"goal_id": goal_id, "headline": "Second check passes", "health": "on_track"}),
    )
    .await;
    let r2 = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(r2["latest_update"]["checks_passed"], 2);
    assert_eq!(r2["latest_update"]["checks_total"], 3);
    post_check_pass(server, person, "C-3", 2, "https://ci.example.com/runs/3").await;
}

async fn assert_historical_update_counts(server: &Server, person: &Value) {
    let read = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["latest_update"]["checks_passed"], 2);
    assert_eq!(read["latest_update"]["checks_total"], 3);
    let history = list_page(server, person, &format!("{GOALS}/G-1/history"), &[]).await;
    let events: Vec<&Value> = history["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|chapter| chapter["events"].as_array().unwrap())
        .collect();
    let mut updates: Vec<_> = events
        .iter()
        .filter(|e| e["kind"] == "update")
        .copied()
        .collect();
    updates.sort_by_key(|e| e["at"].as_str().unwrap().to_owned());
    assert_eq!(updates.len(), 2, "{events:?}");
    assert_eq!(
        (&updates[0]["checks_passed"], &updates[0]["checks_total"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(
        (&updates[1]["checks_passed"], &updates[1]["checks_total"]),
        (&json!(2), &json!(3))
    );
    assert!(
        events
            .iter()
            .filter(|e| e["kind"] != "update")
            .all(|e| e.get("checks_passed").is_none() && e.get("checks_total").is_none())
    );
}

async fn assert_not_yet_follow_through_flow(
    server: &Server,
    person: &Value,
    agent: &Value,
    (goal_id, c2_id, agent_id): (&str, &str, &str),
) {
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/G-1/not-yet"),
        json!({"reason": "Double check C2"}),
    )
    .await
    .error_for_status()
    .unwrap();
    for read in [
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await,
        list_page(server, person, GOALS, &[]).await["items"][0].clone(),
    ] {
        assert!(
            read["confirmation"]["not_yet"]["after_action"].is_null(),
            "{read}"
        );
    }
    let verifier = authorize_for(server, person, "Verifier").await;
    call(server, &verifier, "join_goal", json!({"goal_id": goal_id})).await;
    call(
        server,
        &verifier,
        "add_finding",
        json!({"goal_id": goal_id, "check_id": c2_id, "verdict": "fail"}),
    )
    .await;
    assert!(
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await["confirmation"]["not_yet"]
            ["after_action"]
            .is_null()
    );
    call(
        server,
        agent,
        "add_goal_update",
        json!({"goal_id": goal_id, "headline": "Re-checking C2", "health": "on_track"}),
    )
    .await;
    for read in [
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await,
        list_page(server, person, GOALS, &[]).await["items"][0].clone(),
    ] {
        let action = &read["confirmation"]["not_yet"]["after_action"];
        assert_eq!(action["kind"], "update", "{read}");
        assert_eq!(action["by"]["id"], agent_id, "{read}");
    }
}

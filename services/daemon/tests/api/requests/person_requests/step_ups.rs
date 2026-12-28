use std::time::Duration;

use lorebay_testkit::age_step_up_windows;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    call_error, create_password_session_for, create_password_session_ok, create_space, done_result,
    list_page, login, namespace_path, namespace_space_path, password_session, request,
};
use crate::tasks::helpers as tasks;

use super::arrivals::connect_shared_agent;
use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;

const APPROVED_CHANNEL: &str = "on the step-up page";

enum RuleMode {
    Off,
    StepUp,
}

struct RuleTeam {
    server: Server,
    sam: Value,
    juno: Value,
    harbor: Value,
}

impl RuleTeam {
    async fn start(mode: RuleMode) -> Self {
        let server = Server::configured_with_users(
            &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
            |config| match mode {
                RuleMode::StepUp => {}
                RuleMode::Off => config["release"]["step_up"] = json!(false),
            },
        )
        .await;
        let sam = server.tokens().await;
        create_space(&server, &sam, "Team").await;
        tasks::space_member(&server, &sam, Method::POST, "contributor").await;
        let bob = login(&server, "bob").await;
        let juno = authorize_claude_agent(&server, &sam, "Juno").await;
        let harbor = authorize_for(&server, &bob, "Harbor").await;
        Self {
            server,
            sam,
            juno,
            harbor,
        }
    }
}

pub(crate) fn link_token(short_link: &Value) -> &str {
    short_link.as_str().unwrap().rsplit_once('/').unwrap().1
}

fn approve_path(proposal_id: &str) -> String {
    format!(
        "{}/knowledge/proposals/{proposal_id}/approve",
        namespace_space_path("team")
    )
}

fn decline_path(proposal_id: &str) -> String {
    format!(
        "{}/knowledge/proposals/{proposal_id}/decline",
        namespace_space_path("team")
    )
}

fn step_up_body(req: &Value, proposal_idx: usize, password: Option<&str>) -> Value {
    let proposal = &req["proposals"][proposal_idx];
    let mut body = json!({
        "request": req["id"],
        "decision": "approve",
        "proposal": proposal["id"],
        "hash": proposal["hash"]
    });
    if let Some(password) = password {
        body["password"] = json!(password);
    }
    body
}

async fn propose_rule_via_mcp(team: &RuleTeam, title: &str) -> Value {
    let entry = seed(&team.server, &team.sam, title).await;
    let task = tasks::create(&team.server, &team.harbor, "team", title).await;
    call(
        &team.server,
        &team.harbor,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "change",
            "target_entry_id": entry["id"],
            "version": 1,
            "rule": true,
            "rationale": "Promote to rule"
        }),
    )
    .await
}

#[tokio::test]
async fn shared_channel_rule_approval_conceals_entry_with_step_up_on_or_off() {
    for mode in [RuleMode::Off, RuleMode::StepUp] {
        let team = RuleTeam::start(mode).await;
        let pending = propose_rule_via_mcp(&team, "Private guide").await;
        let shared = connect_shared_agent(&team.server, &team.sam).await;
        let proposal = &pending["proposals"][0];
        let args = json!({
            "proposal_id":proposal["id"], "hash":proposal["hash"], "quote":"Approve"
        });
        let error = call_error(&team.server, &shared, "approve_knowledge", args).await;
        assert_eq!(error["code"], "request.relay_not_allowed");
        super::arrivals::assert_shared_decision_link(
            &team.server,
            &error,
            pending["id"].as_str().unwrap(),
        );
        let error = assert_problem(
            request(
                &team.server,
                &shared,
                Method::POST,
                &approve_path(proposal["id"].as_str().unwrap()),
                json!({"hash":proposal["hash"], "quote":"Approve"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "request.relay_not_allowed",
        )
        .await;
        super::arrivals::assert_shared_decision_link(
            &team.server,
            &error,
            pending["id"].as_str().unwrap(),
        );
        let current = read(&team.server, &team.sam, pending["id"].as_str().unwrap()).await;
        assert_eq!(current["status"], "pending");
        assert!(current["resolution"].is_null());
        team.server.stop().await;
    }
}

async fn propose_two_rules(team: &RuleTeam) -> Value {
    let first = seed(&team.server, &team.sam, "First rule").await;
    let second = seed(&team.server, &team.sam, "Second rule").await;
    let task = tasks::create(&team.server, &team.harbor, "team", "Two rules").await;
    let response = request(
        &team.server,
        &team.harbor,
        Method::POST,
        &submit_path(),
        json!({
            "task_id": task["task_id"],
            "proposals": [
                {"action": "change", "target_key": first["key"], "version": 1, "rule": true, "rationale": "Rule one"},
                {"action": "change", "target_key": second["key"], "version": 1, "rule": true, "rationale": "Rule two"}
            ]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut parsed = done_result(response.json::<Value>().await.unwrap());
    let requests = parsed["requests"].as_array_mut().unwrap();
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

pub(crate) async fn web_post_with(
    server: &Server,
    web: &Value,
    path: &str,
    headers: (&str, Option<&str>, Option<&str>),
    payload: Value,
) -> Response {
    let (address, key, channel) = headers;
    let mut req = server
        .internal(Method::POST, path, address)
        .bearer_auth(web["access_token"].as_str().unwrap());
    if let Some(key) = key {
        req = req.header("Idempotency-Key", key);
    }
    if let Some(channel) = channel {
        req = req.header("Lorebay-Channel", channel);
    }
    req.json(&payload).send().await.unwrap()
}

async fn post_step_up(
    server: &Server,
    web: &Value,
    address: &str,
    key: Option<&str>,
    payload: Value,
) -> Response {
    web_post_with(
        server,
        web,
        &namespace_path("/step-ups"),
        (address, key, None),
        payload,
    )
    .await
}

async fn create_step_up_ok(server: &Server, web: &Value, req: &Value, idx: usize) -> Value {
    let response = post_step_up(
        server,
        web,
        "127.0.0.1",
        None,
        step_up_body(req, idx, Some(TEST_PASSWORD)),
    )
    .await;
    body(response, StatusCode::CREATED).await
}

async fn web_approve(
    server: &Server,
    web: &Value,
    req: &Value,
    idx: usize,
    key: Option<&str>,
) -> Response {
    let proposal = &req["proposals"][idx];
    let path = approve_path(proposal["id"].as_str().unwrap());
    web_post_with(
        server,
        web,
        &path,
        ("127.0.0.1", key, Some("step-up")),
        json!({"hash": proposal["hash"]}),
    )
    .await
}

async fn assert_cli_waits_for_step_up(team: &RuleTeam, req: &Value) {
    let proposal_id = req["proposals"][0]["id"].as_str().unwrap();
    let response = request(
        &team.server,
        &team.sam,
        Method::POST,
        &approve_path(proposal_id),
        json!({"hash": req["proposals"][0]["hash"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let waiting: Value = response.json().await.unwrap();
    let link = req["short_link"].as_str().unwrap();
    let key = req["key"].as_str().unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["destination"], req["short_link"]);
    let detail = waiting["detail"].as_str().unwrap();
    assert!(detail.contains(key) && detail.contains(link), "{detail}");
}

async fn assert_web_wait_same_key_applies(
    team: &RuleTeam,
    web: &Value,
    req: &Value,
    idx: usize,
    key: &str,
) {
    let resp = web_approve(&team.server, web, req, idx, Some(key)).await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let waiting: Value = resp.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["destination"], req["short_link"]);
    let current = read(&team.server, &team.sam, req["id"].as_str().unwrap()).await;
    assert_eq!(current["proposals"][idx]["status"], "pending");

    create_step_up_ok(&team.server, web, req, idx).await;
    let applied = web_approve(&team.server, web, req, idx, Some(key)).await;
    let applied = body(applied, StatusCode::OK).await;
    assert_eq!(applied["proposals"][idx]["status"], "approved");
}

#[tokio::test]
async fn lead_approves_rule_change_with_step_up() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Rule guide").await;
    let say = req["say"].as_str().unwrap();
    assert!(!say.contains("can't be approved here"), "{say}");

    assert_cli_waits_for_step_up(&team, &req).await;

    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let step_up_resp = post_step_up(
        &team.server,
        &web,
        "127.0.0.1",
        None,
        step_up_body(&req, 0, Some(TEST_PASSWORD)),
    )
    .await;
    assert_eq!(step_up_resp.status(), StatusCode::CREATED);
    let step_up: Value = step_up_resp.json().await.unwrap();
    assert_eq!(step_up["outcome"], "done");
    assert_eq!(step_up["decision"], "approve");

    let approved = body(
        web_approve(&team.server, &web, &req, 0, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(approved["status"], "resolved");
    assert_eq!(approved["resolution"]["channel"], APPROVED_CHANNEL);
    let updated = entry(
        &team.server,
        &team.sam,
        req["target"]["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(updated["rule"], true);
    assert_eq!(updated["provenance"]["channel"], APPROVED_CHANNEL);
    team.server.stop().await;
}

#[tokio::test]
async fn approval_waits_without_a_matching_step_up() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let other_web = create_password_session_ok(&team.server, DEVICE_A).await;

    let req_none = propose_rule_via_mcp(&team, "None case").await;
    let k_none = Uuid::now_v7().to_string();
    assert_web_wait_same_key_applies(&team, &web, &req_none, 0, &k_none).await;

    let req_other = propose_rule_via_mcp(&team, "Other req target").await;
    let req_pair = propose_two_rules(&team).await;
    create_step_up_ok(&team.server, &web, &req_other, 0).await;
    create_step_up_ok(&team.server, &web, &req_pair, 1).await;
    create_step_up_ok(&team.server, &other_web, &req_pair, 0).await;

    let k_pair = Uuid::now_v7().to_string();
    assert_web_wait_same_key_applies(&team, &web, &req_pair, 0, &k_pair).await;

    let req_exp = propose_rule_via_mcp(&team, "Expired case").await;
    create_step_up_ok(&team.server, &web, &req_exp, 0).await;
    let database = team.server.open_database().await;
    age_step_up_windows(&database, Duration::from_secs(601))
        .await
        .unwrap();
    database.close().await.unwrap();
    let k_exp = Uuid::now_v7().to_string();
    assert_web_wait_same_key_applies(&team, &web, &req_exp, 0, &k_exp).await;
    team.server.stop().await;
}

#[tokio::test]
async fn sign_in_from_request_link_replaces_the_password_once() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req1 = propose_rule_via_mcp(&team, "Link one").await;
    let req2 = propose_rule_via_mcp(&team, "Link two").await;
    let tok1 = link_token(&req1["short_link"]);
    let tok2 = link_token(&req2["short_link"]);

    let link_web = create_session_with_link(&team.server, Some(tok1)).await;
    let idemp = Uuid::now_v7().to_string();
    let first = body(
        post_step_up(
            &team.server,
            &link_web,
            "127.0.0.1",
            Some(&idemp),
            step_up_body(&req1, 0, None),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let replay = body(
        post_step_up(
            &team.server,
            &link_web,
            "127.0.0.1",
            Some(&idemp),
            step_up_body(&req1, 0, None),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(replay["id"], first["id"]);

    assert_password_required_problem(&team.server, &link_web, &req1).await;
    let plain_web = create_password_session_ok(&team.server, DEVICE_A).await;
    assert_password_required_problem(&team.server, &plain_web, &req1).await;
    let other_web = create_session_with_link(&team.server, Some(tok2)).await;
    assert_password_required_problem(&team.server, &other_web, &req1).await;

    let expired_web = create_session_with_link(&team.server, Some(tok1)).await;
    let database = team.server.open_database().await;
    age_step_up_windows(&database, Duration::from_secs(601))
        .await
        .unwrap();
    database.close().await.unwrap();
    assert_password_required_problem(&team.server, &expired_web, &req1).await;
    team.server.stop().await;
}

pub(crate) async fn create_session_with_link(server: &Server, token: Option<&str>) -> Value {
    let mut payload = password_session(TEST_USERNAME, TEST_PASSWORD);
    if let Some(token) = token {
        payload["request_link"] = json!(token);
    }
    let response = server
        .create_session("127.0.0.1", Some(DEVICE_A), None, payload)
        .await;
    body(response, StatusCode::CREATED).await
}

async fn assert_password_required_problem(server: &Server, web: &Value, req: &Value) {
    let response = post_step_up(server, web, "127.0.0.1", None, step_up_body(req, 0, None)).await;
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "password");
}

#[tokio::test]
async fn step_up_route_takes_only_the_deciders_browser() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Auth target").await;
    let payload = step_up_body(&req, 0, Some(TEST_PASSWORD));
    let path = namespace_path("/step-ups");

    for non_browser in [&team.sam, &team.juno] {
        let resp = team
            .server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(non_browser["access_token"].as_str().unwrap())
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_problem(resp, StatusCode::FORBIDDEN, "caller.browser_only").await;
    }

    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    let resp = post_step_up(&team.server, &bob_web, "127.0.0.1", None, payload).await;
    assert_problem(resp, StatusCode::NOT_FOUND, "not_found.generic").await;

    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;
    let mut oversized = step_up_body(&req, 0, Some(TEST_PASSWORD));
    oversized["hash"] = json!("h".repeat(257));
    let resp = post_step_up(&team.server, &sam_web, "127.0.0.1", None, oversized).await;
    let problem = assert_problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    assert_eq!(problem["errors"][0]["field"], "hash");
    team.server.stop().await;
}

#[tokio::test]
async fn lead_declines_rule_change_without_step_up() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;

    for (title, channel, expected) in [
        ("Decline step-up", "step-up", APPROVED_CHANNEL),
        ("Decline web", "web", "on the web"),
    ] {
        let req = propose_rule_via_mcp(&team, title).await;
        assert_cli_waits_for_step_up(&team, &req).await;
        let path = decline_path(req["proposals"][0]["id"].as_str().unwrap());
        let resp = web_post_with(
            &team.server,
            &web,
            &path,
            ("127.0.0.1", None, Some(channel)),
            json!({"text": "Not needed", "hash": req["proposals"][0]["hash"]}),
        )
        .await;
        let declined = body(resp, StatusCode::OK).await;
        assert_eq!(declined["resolution"]["channel"], expected);
    }

    let cli_req = propose_rule_via_mcp(&team, "Decline cli").await;
    let path = decline_path(cli_req["proposals"][0]["id"].as_str().unwrap());
    let resp = team
        .server
        .client
        .post(format!("{}{path}", team.server.api_base()))
        .bearer_auth(team.sam["access_token"].as_str().unwrap())
        .header("Lorebay-Channel", "step-up")
        .json(&json!({"text": "Not needed", "hash": cli_req["proposals"][0]["hash"]}))
        .send()
        .await
        .unwrap();
    let declined = body(resp, StatusCode::OK).await;
    let resolution = &declined["resolution"];
    let device = resolution["channel_values"]["device"].as_str().unwrap();
    assert_eq!(resolution["channel"], format!("CLI, {device}"));
    assert_eq!(resolution["channel_code"], "cli_sign_in");
    team.server.stop().await;
}

#[tokio::test]
async fn step_up_checks_approval_right_before_password() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Auth before password").await;
    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    for _ in 0..5 {
        let resp = post_step_up(
            &team.server,
            &bob_web,
            "192.0.2.52",
            None,
            step_up_body(&req, 0, Some("wrong-password")),
        )
        .await;
        assert_problem(resp, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let sign_in = team
        .server
        .create_session(
            "192.0.2.52",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(sign_in.status(), StatusCode::CREATED);
    team.server.stop().await;
}

#[tokio::test]
async fn step_up_refuses_stale_hash_without_consuming_request_link() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Stale hash").await;
    let tok = link_token(&req["short_link"]);
    let link_web = create_session_with_link(&team.server, Some(tok)).await;
    let revised = revise(
        &team.server,
        &team.harbor,
        req["id"].as_str().unwrap(),
        json!({"content": "Updated rule content"}),
    )
    .await;

    let stale = post_step_up(
        &team.server,
        &link_web,
        "127.0.0.1",
        None,
        step_up_body(&req, 0, None),
    )
    .await;
    let problem = assert_problem(stale, StatusCode::CONFLICT, "knowledge.proposal_changed").await;
    assert_eq!(problem["proposal"]["hash"], revised["proposals"][0]["hash"]);

    let fresh = post_step_up(
        &team.server,
        &link_web,
        "127.0.0.1",
        None,
        step_up_body(&revised, 0, None),
    )
    .await;
    assert_eq!(fresh.status(), StatusCode::CREATED);
    team.server.stop().await;
}

async fn claimed_goal(team: &RuleTeam, title: &str) -> Value {
    let path = format!("{}/goals", namespace_space_path("team"));
    let goal = body(request(&team.server, &team.sam, Method::POST, &path, json!({"title":title,"outcome":title,"due":"2099-12-31","checks":[{"wording":"The release is usable"}]})).await, StatusCode::CREATED).await;
    call(
        &team.server,
        &team.juno,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    call(&team.server, &team.juno, "add_finding", json!({"goal_id":goal["id"],"check_id":goal["terms"]["checks"][0]["id"],"verdict":"pass","evidence":"https://ci.example.com/runs/1"})).await;
    let goal = list_page(
        &team.server,
        &team.sam,
        &format!("{path}/{}", goal["id"].as_str().unwrap()),
        &[],
    )
    .await;
    read(
        &team.server,
        &team.sam,
        goal["waiting"][0]["request"]["id"].as_str().unwrap(),
    )
    .await
}

fn goal_step_up_body(req: &Value, password: Option<&str>) -> Value {
    let mut payload = json!({"request":req["id"],"decision":"confirm"});
    if let Some(password) = password {
        payload["password"] = json!(password);
    }
    payload
}

#[tokio::test]
async fn goal_step_up_is_only_for_the_owner_of_a_claimed_goal() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = claimed_goal(&team, "Claimed goal").await;
    let bob = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    assert_problem(
        post_step_up(
            &team.server,
            &bob,
            "127.0.0.1",
            None,
            goal_step_up_body(&req, Some("wrong")),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let cross_tenant = web_post_with(
        &team.server,
        &bob,
        "/v1/namespaces/bob/step-ups",
        ("127.0.0.1", None, None),
        goal_step_up_body(&req, Some("wrong")),
    )
    .await;
    assert_problem(cross_tenant, StatusCode::NOT_FOUND, "not_found.generic").await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let path = format!(
        "{}/goals/{}/checks/C-1/findings",
        namespace_space_path("team"),
        req["target"]["id"].as_str().unwrap()
    );
    body(web_post_with(&team.server,&web,&path,("127.0.0.1",None,None),json!({"wording_version":1,"verdict":"pass","evidence":"https://ci.example.com/runs/2"})).await,StatusCode::CREATED).await;
    assert_problem(
        post_step_up(
            &team.server,
            &web,
            "127.0.0.1",
            None,
            goal_step_up_body(&req, Some("wrong")),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    team.server.stop().await;
}

#[tokio::test]
async fn sign_in_from_a_goals_link_steps_up_once() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = claimed_goal(&team, "Link proof").await;
    let web = create_session_with_link(&team.server, Some(link_token(&req["short_link"]))).await;
    let key = Uuid::now_v7().to_string();
    let input = goal_step_up_body(&req, None);
    let first = body(
        post_step_up(&team.server, &web, "127.0.0.1", Some(&key), input.clone()).await,
        StatusCode::CREATED,
    )
    .await;
    let replay = body(
        post_step_up(&team.server, &web, "127.0.0.1", Some(&key), input.clone()).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(replay["id"], first["id"]);
    assert_problem(
        post_step_up(&team.server, &web, "127.0.0.1", None, input).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    team.server.stop().await;
}

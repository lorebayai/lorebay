use crate::accounts::personal_tokens;
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use lorebay_testkit::age_step_up_windows;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    call_error, create_password_session_for, create_password_session_ok, create_space, done_result,
    list_page, login, namespace_path, namespace_space_path, password_session, request, web_page,
};
use crate::idempotency::send as send_keyed;
use crate::tasks::helpers as tasks;

use super::arrivals::connect_shared_agent;
use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;

const APPROVED_CHANNEL: &str = "on the step-up page";

enum RuleMode {
    Off,
    SingleAction,
    StepUp,
    TokenStepUp,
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
                RuleMode::Off => config["release"]["step_up"] = json!(false),
                RuleMode::SingleAction => config["sign_in"]["fresh_for"] = json!("0s"),
                RuleMode::StepUp => {}
                RuleMode::TokenStepUp => config["sign_in"]["fresh_for"] = json!("15m"),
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
    assert_eq!(waiting["interval"], 1);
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
    let team = RuleTeam::start(RuleMode::SingleAction).await;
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

async fn age_browser_proof(server: &Server, web: &Value) {
    use sea_orm::sea_query::ExprTrait as _;

    let session = Uuid::parse_str(web["session"]["id"].as_str().unwrap()).unwrap();
    let database = server.open_database().await;
    let old = (Utc::now() - TimeDelta::hours(2)).fixed_offset();
    database
        .execute(
            &Query::update()
                .table(Alias::new("session"))
                .value(Alias::new("proved_at"), old)
                .value(Alias::new("qualifying_signed_in_at"), old)
                .and_where(Expr::col(Alias::new("id")).eq(session))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

#[tokio::test]
async fn step_up_decision_reports_expired_browser_proof() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Release checklist").await;
    let web = create_session_with_link(&team.server, Some(link_token(&req["short_link"]))).await;
    let path = by_key(req["id"].as_str().unwrap());
    let read = || web_page(&team.server, &web, &path, &[]);
    assert_eq!(
        read().await["step_up"]["decisions"][0]["fresh_sign_in"],
        false
    );
    age_browser_proof(&team.server, &web).await;
    assert_eq!(
        read().await["step_up"]["decisions"][0]["fresh_sign_in"],
        true
    );
    assert_password_required_problem(&team.server, &web, &req).await;
    team.server.stop().await;
}

#[tokio::test]
async fn step_up_password_covers_token_creation_on_same_browser() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Release checklist").await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let other = create_password_session_ok(&team.server, DEVICE_A).await;
    age_browser_proof(&team.server, &web).await;
    age_browser_proof(&team.server, &other).await;
    create_step_up_ok(&team.server, &web, &req, 0).await;
    body(
        web_approve(&team.server, &web, &req, 0, None).await,
        StatusCode::OK,
    )
    .await;
    let path = namespace_path("/tokens");
    let create_token = async |session: &Value, name: &str| {
        let key = Uuid::now_v7().to_string();
        send_keyed(
            &team.server,
            session,
            (Method::POST, &path, &key),
            json!({"name":name}),
        )
        .await
    };
    assert_eq!(
        create_token(&web, "release-reviewer").await.status(),
        StatusCode::CREATED,
    );
    assert_problem(
        create_token(&other, "second-reviewer").await,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    age_browser_proof(&team.server, &web).await;
    assert_problem(
        create_token(&web, "later-reviewer").await,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    team.server.stop().await;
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
            .json(&step_up_body(&req, 0, None))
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
    let team = RuleTeam::start(RuleMode::SingleAction).await;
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
    let team = RuleTeam::start(RuleMode::SingleAction).await;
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

async fn batch_proposal_hash(team: &RuleTeam, req_id: &str, query: &str) -> String {
    let response = team
        .server
        .internal(
            Method::GET,
            &format!(
                "{}/knowledge/proposals?batch={req_id}{query}",
                namespace_space_path("team")
            ),
            "127.0.0.1",
        )
        .bearer_auth(team.sam["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    body["items"][0]["proposals"][0]["change"]["hash"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn approve_knowledge_applies_edit_of_rule_change_only_after_its_step_up() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Rule edit").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let proposed_hash = req["proposals"][0]["hash"].as_str().unwrap();
    let key = Uuid::now_v7().to_string();
    let web = create_password_session_ok(&team.server, DEVICE_A).await;

    let wait_resp = web_post_with(
        &team.server,
        &web,
        &approve_path(prop_id),
        ("127.0.0.1", Some(&key), Some("step-up")),
        json!({"hash": proposed_hash, "edit": {"content": "Sam edited rule"}}),
    )
    .await;
    assert_eq!(wait_resp.status(), StatusCode::ACCEPTED);
    let waiting: Value = wait_resp.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["proposal_id"], prop_id);

    let entry_key = req["target"]["key"].as_str().unwrap();
    assert_ne!(
        entry(&team.server, &team.sam, entry_key).await["content"],
        "Sam edited rule"
    );

    let sam_view = read(&team.server, &team.sam, req_id).await;
    assert_eq!(sam_view["proposals"][0]["edited"], true);
    assert_eq!(sam_view["proposals"][0]["new_content"], "Sam edited rule");
    let edited_hash = sam_view["proposals"][0]["hash"].as_str().unwrap();
    assert_ne!(edited_hash, proposed_hash);

    let agent_view = read(&team.server, &team.juno, req_id).await;
    assert_eq!(agent_view["proposals"][0]["hash"], proposed_hash);
    assert!(agent_view["proposals"][0].get("edited").is_none());
    assert_eq!(batch_proposal_hash(&team, req_id, "").await, proposed_hash);
    assert_eq!(
        batch_proposal_hash(&team, req_id, "&include_held_edits=true").await,
        edited_hash
    );

    create_step_up_ok(&team.server, &web, &sam_view, 0).await;
    let applied = web_post_with(
        &team.server,
        &web,
        &approve_path(prop_id),
        ("127.0.0.1", Some(&key), Some("step-up")),
        json!({"hash": edited_hash}),
    )
    .await;
    let applied = body(applied, StatusCode::OK).await;
    assert_eq!(applied["proposals"][0]["status"], "approved");
    assert_eq!(applied["applied"]["edited"], true);
    let updated = entry(&team.server, &team.sam, entry_key).await;
    assert_eq!(updated["content"], "Sam edited rule");
    assert_eq!(updated["provenance"]["edited_by"]["name"], "alice");
    team.server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_keeps_held_edit_after_text_limit_drops() {
    let mut team = RuleTeam::start(RuleMode::StepUp).await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let content = "a".repeat(2_000);
    let (req_id, prop_id, _) = propose_and_hold_rule_edit(&team, &web, "Held rule", &content).await;
    let directory = team.server.stop().await;
    team.server = Server::restart_with_users_configured(
        directory,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["texts"]["knowledge_entry"] = json!(1_000),
    )
    .await;
    let review = read(&team.server, &team.sam, &req_id).await;
    let hash = review["proposals"][0]["hash"].as_str().unwrap();
    assert_eq!(review["proposals"][0]["new_content"], content);
    assert_problem(
        web_post_with(
            &team.server,
            &web,
            &approve_path(&prop_id),
            ("127.0.0.1", None, Some("step-up")),
            json!({"hash": hash, "edit": {"content": "b".repeat(1_001)}}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    create_step_up_ok(&team.server, &web, &review, 0).await;
    let response = web_approve(&team.server, &web, &review, 0, None).await;
    let approved = body(response, StatusCode::OK).await;
    assert_eq!(approved["applied"]["edited"], true);
    let entry_key = review["target"]["key"].as_str().unwrap();
    assert_eq!(
        entry(&team.server, &team.sam, entry_key).await["content"],
        content
    );
    team.server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_refuses_first_edit_when_second_decider_replaces_it() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    tasks::space_member(&team.server, &team.sam, Method::PATCH, "admin").await;
    let req = propose_rule_via_mcp(&team, "Race rule").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let proposed_hash = req["proposals"][0]["hash"].as_str().unwrap();
    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;
    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;

    let first_wait = web_post_with(
        &team.server,
        &sam_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": proposed_hash, "edit": {"content": "Sam edit"}}),
    )
    .await;
    assert_eq!(first_wait.status(), StatusCode::ACCEPTED);
    let sam_view = read(&team.server, &team.sam, req_id).await;
    let sam_hash = sam_view["proposals"][0]["hash"].as_str().unwrap();
    assert_ne!(sam_hash, proposed_hash);

    // Bob sees the proposed text, not Sam's edit, and replaces the held edit.
    let bob_tokens = login(&team.server, "bob").await;
    let bob_before = read(&team.server, &bob_tokens, req_id).await;
    assert_eq!(bob_before["proposals"][0]["hash"], proposed_hash);
    let second_wait = web_post_with(
        &team.server,
        &bob_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": proposed_hash, "edit": {"content": "Bob edit"}}),
    )
    .await;
    assert_eq!(second_wait.status(), StatusCode::ACCEPTED);

    let err = assert_problem(
        web_approve(&team.server, &sam_web, &sam_view, 0, None).await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    assert!(err["proposal"]["difference"].is_array());
    team.server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_refuses_old_rule_step_up_after_same_text_rebase() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    tasks::space_member(&team.server, &team.sam, Method::PATCH, "admin").await;
    let req = propose_rule_via_mcp(&team, "Rebase rule").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let proposed_hash = req["proposals"][0]["hash"].as_str().unwrap();
    let entry_key = req["target"]["key"].as_str().unwrap();
    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;

    let wait_resp = web_post_with(
        &team.server,
        &sam_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": proposed_hash, "edit": {"content": "Published body"}}),
    )
    .await;
    assert_eq!(wait_resp.status(), StatusCode::ACCEPTED);
    let sam_view = read(&team.server, &team.sam, req_id).await;
    create_step_up_ok(&team.server, &sam_web, &sam_view, 0).await;

    let bob_tokens = login(&team.server, "bob").await;
    change_entry(
        &team.server,
        &bob_tokens,
        entry_key,
        json!({"content": "Published body"}),
    )
    .await;

    assert_problem(
        web_approve(&team.server, &sam_web, &sam_view, 0, None).await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    let current = entry(&team.server, &team.sam, entry_key).await;
    assert_eq!(current["version"], 2);
    assert_eq!(current["rule"], false);
    team.server.stop().await;
}

async fn not_me_reopen(server: &Server, person: &Value, req_id: &str) -> Value {
    let decided = read(server, person, req_id).await;
    let path = format!("{}/not-me", by_key(req_id));
    let response = request(
        server,
        person,
        Method::POST,
        &path,
        json!({"decision": decided["resolution"]["not_me"]["decision"]}),
    )
    .await;
    body(response, StatusCode::OK).await
}

async fn not_me_entry_reopen(server: &Server, person: &Value, req: &Value) -> Value {
    let req_id = req["id"].as_str().unwrap();
    let entry_key = req["target"]["key"].as_str().unwrap();
    let response = request(
        server,
        person,
        Method::POST,
        &format!("{}/{entry_key}/not-me", knowledge_path()),
        json!({"version": 2, "confirm": true}),
    )
    .await;
    body(response, StatusCode::OK).await;
    read(server, person, req_id).await
}

#[tokio::test]
async fn approve_knowledge_keeps_rule_edit_across_taken_back_handoff() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = propose_rule_via_mcp(&team, "Reopened rule").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let hash = req["proposals"][0]["hash"].as_str().unwrap();
    let decline_args = json!({"proposal_id": prop_id, "hash": hash, "quote": "Hold off"});
    call(&team.server, &team.juno, "decline_knowledge", decline_args).await;
    let reopened = not_me_reopen(&team.server, &team.sam, req_id).await;
    let reopened_hash = reopened["proposals"][0]["hash"].as_str().unwrap();

    let resp = request(
        &team.server,
        &team.sam,
        Method::POST,
        &approve_path(prop_id),
        json!({"hash": reopened_hash, "edit": {"content": "Kept after not me"}}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let waiting: Value = resp.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["proposal_id"], prop_id);
    let after = read(&team.server, &team.sam, req_id).await;
    assert_eq!(after["proposals"][0]["edited"], true);
    assert_eq!(after["proposals"][0]["new_content"], "Kept after not me");
    assert_plain_handoff_refuses_edit(&team).await;
    team.server.stop().await;
}

async fn propose_plain_change(team: &RuleTeam, title: &str, content: &str) -> Value {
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
            "content": content,
            "rationale": "Update note"
        }),
    )
    .await
}

async fn assert_plain_handoff_refuses_edit(team: &RuleTeam) {
    // A non-Rule proposal cannot hold a draft across the browser handoff, so refuse visibly.
    let plain = propose_plain_change(team, "Plain note", "Agent note").await;
    let plain_id = plain["id"].as_str().unwrap();
    let plain_prop = plain["proposals"][0]["id"].as_str().unwrap();
    let plain_hash = plain["proposals"][0]["hash"].as_str().unwrap();
    call(
        &team.server,
        &team.juno,
        "decline_knowledge",
        json!({"proposal_id": plain_prop, "hash": plain_hash, "quote": "No"}),
    )
    .await;
    let plain_reopened = not_me_reopen(&team.server, &team.sam, plain_id).await;
    assert_problem(
        request(
            &team.server,
            &team.sam,
            Method::POST,
            &approve_path(plain_prop),
            json!({
                "hash": plain_reopened["proposals"][0]["hash"],
                "edit": {"content": "Must not be dropped"}
            }),
        )
        .await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
}

#[tokio::test]
async fn approve_knowledge_replay_keeps_original_unedited_applied_version() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    tasks::space_member(&team.server, &team.sam, Method::PATCH, "admin").await;
    let req = propose_plain_change(&team, "Replay note", "Agent proposal").await;
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let hash = req["proposals"][0]["hash"].as_str().unwrap();
    let key = Uuid::now_v7().to_string();
    let payload = json!({"hash": hash, "quote": "Approve this"});

    let first = web_post_with(
        &team.server,
        &team.juno,
        &approve_path(prop_id),
        ("127.0.0.1", Some(&key), None),
        payload.clone(),
    )
    .await;
    let first = body(first, StatusCode::OK).await;
    assert_eq!(first["applied"]["version"], 2);
    assert_eq!(first["applied"]["edited"], false);
    assert!(first["applied"]["edited_by"].is_null());

    let reopened = not_me_entry_reopen(&team.server, &team.sam, &req).await;
    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    let later = web_post_with(
        &team.server,
        &bob_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({
            "hash": reopened["proposals"][0]["hash"],
            "edit": {"content": "Bob later edit"}
        }),
    )
    .await;
    let later = body(later, StatusCode::OK).await;
    assert_eq!(later["applied"]["version"], 4);
    assert_eq!(later["applied"]["edited"], true);
    assert_eq!(later["applied"]["edited_by"]["name"], "bob");

    let replayed = web_post_with(
        &team.server,
        &team.juno,
        &approve_path(prop_id),
        ("127.0.0.1", Some(&key), None),
        payload,
    )
    .await;
    let replayed = body(replayed, StatusCode::OK).await;
    assert_eq!(replayed["applied"]["version"], 2);
    assert_eq!(replayed["applied"]["edited"], false);
    assert!(replayed["applied"]["edited_by"].is_null());
    team.server.stop().await;
}

async fn batch_proposal_item(team: &RuleTeam, req_id: &str, query: &str) -> Value {
    let response = team
        .server
        .internal(
            Method::GET,
            &format!(
                "{}/knowledge/proposals?batch={req_id}{query}",
                namespace_space_path("team")
            ),
            "127.0.0.1",
        )
        .bearer_auth(team.sam["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    body["items"][0]["proposals"][0].clone()
}

fn assert_restored_diff(diff: &[Value], entry_summary: &str, body: &str, label: &str) {
    assert!(
        diff.iter()
            .any(|row| row.as_str().unwrap().starts_with("Restores ")),
        "expected Restores row on {label} in {diff:?}"
    );
    assert!(
        diff.iter()
            .any(|row| row.as_str().unwrap() == format!("Summary: {entry_summary}")),
        "expected Summary row on {label} in {diff:?}"
    );
    assert_eq!(
        diff.last().unwrap().as_str().unwrap(),
        format!("{{+{body}+}}"),
        "expected full restored body on {label} in {diff:?}"
    );
}

async fn propose_deleted_rule_restore(team: &RuleTeam, title: &str) -> (String, String, Value) {
    let mut input = creation(title);
    input.as_object_mut().unwrap().remove("action");
    input["summary"] = json!(">= 100 units qualify for bulk orders");
    let entry = body(
        request(
            &team.server,
            &team.sam,
            Method::POST,
            &knowledge_path(),
            input,
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let entry_key = entry["key"].as_str().unwrap();
    let entry_summary = entry["summary"].as_str().unwrap().to_owned();
    let entry_content = entry["content"].as_str().unwrap().to_owned();
    delete_entry(&team.server, &team.sam, entry_key).await;
    let task = tasks::create(&team.server, &team.harbor, "team", "Restore").await;
    let req = call(
        &team.server,
        &team.harbor,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "change",
            "target_entry_id": entry["id"],
            "version": 2,
            "rule": true,
            "rationale": "Restore as rule"
        }),
    )
    .await;
    (entry_summary, entry_content, req)
}

#[tokio::test]
async fn approve_knowledge_restoring_deleted_entry_shows_full_body_as_added() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let (entry_summary, entry_content, req) =
        propose_deleted_rule_restore(&team, "Deleted rule").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let hash = req["proposals"][0]["hash"].as_str().unwrap();
    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;
    assert_problem(
        web_post_with(
            &team.server,
            &sam_web,
            &approve_path(prop_id),
            ("127.0.0.1", None, Some("step-up")),
            json!({"hash": hash, "edit": {"content": "Must not edit restore"}}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let proposal = batch_proposal_item(&team, req_id, "&include_held_edits=true").await;
    assert!(proposal["edited"].is_null());
    assert_eq!(proposal["before"]["summary"], "");
    assert_eq!(proposal["change"]["entry"]["summary"], entry_summary);
    assert_eq!(proposal["change"]["text_changed"], true);
    let diff = proposal["change"]["difference"].as_array().unwrap();
    assert_restored_diff(diff, &entry_summary, &entry_content, "pending review");

    let sam_view = read(&team.server, &team.sam, req_id).await;
    create_step_up_ok(&team.server, &sam_web, &sam_view, 0).await;
    let applied = web_post_with(
        &team.server,
        &sam_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": hash}),
    )
    .await;
    let applied = body(applied, StatusCode::OK).await;
    assert_eq!(applied["proposals"][0]["status"], "approved");
    let decided = read(&team.server, &team.sam, req_id).await;
    let decided_diff = decided["words"]["proposals"][0]["difference"]
        .as_array()
        .unwrap();
    assert_restored_diff(
        decided_diff,
        &entry_summary,
        &entry_content,
        "decided request",
    );
    team.server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_refuses_edit_when_step_up_is_not_served() {
    let team = RuleTeam::start(RuleMode::Off).await;
    let req = propose_rule_via_mcp(&team, "Step-up off edit").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let hash = req["proposals"][0]["hash"].as_str().unwrap();
    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;

    assert_problem(
        web_post_with(
            &team.server,
            &sam_web,
            &approve_path(prop_id),
            ("127.0.0.1", None, Some("step-up")),
            json!({"hash": hash, "edit": {"content": "Must not be dropped"}}),
        )
        .await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let after = read(&team.server, &team.sam, req_id).await;
    assert!(after["proposals"][0]["edited"].is_null());
    assert_ne!(after["proposals"][0]["new_content"], "Must not be dropped");

    let wait = web_post_with(
        &team.server,
        &sam_web,
        &approve_path(prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": hash}),
    )
    .await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    let waiting: Value = wait.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    team.server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_refuses_handoff_edit_when_step_up_is_not_served() {
    let team = RuleTeam::start(RuleMode::Off).await;
    let req = propose_rule_via_mcp(&team, "Off handoff edit").await;
    let req_id = req["id"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    let hash = req["proposals"][0]["hash"].as_str().unwrap();
    let decline_args = json!({"proposal_id": prop_id, "hash": hash, "quote": "Hold off"});
    call(&team.server, &team.juno, "decline_knowledge", decline_args).await;
    let reopened = not_me_reopen(&team.server, &team.sam, req_id).await;
    let reopened_hash = reopened["proposals"][0]["hash"].as_str().unwrap();

    assert_problem(
        request(
            &team.server,
            &team.sam,
            Method::POST,
            &approve_path(prop_id),
            json!({"hash": reopened_hash, "edit": {"content": "Must not hold"}}),
        )
        .await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let after = read(&team.server, &team.sam, req_id).await;
    assert!(after["proposals"][0]["edited"].is_null());
    assert_ne!(after["proposals"][0]["new_content"], "Must not hold");
    team.server.stop().await;
}

async fn propose_and_hold_rule_edit(
    team: &RuleTeam,
    web: &Value,
    title: &str,
    content: &str,
) -> (String, String, String) {
    let req = propose_rule_via_mcp(team, title).await;
    let req_id = req["id"].as_str().unwrap().to_owned();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap().to_owned();
    let original_hash = req["proposals"][0]["hash"].as_str().unwrap().to_owned();
    let wait = web_post_with(
        &team.server,
        web,
        &approve_path(&prop_id),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": original_hash, "edit": {"content": content}}),
    )
    .await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    (req_id, prop_id, original_hash)
}

#[tokio::test]
async fn decline_knowledge_accepts_original_and_held_hashes_after_rule_edit() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let sam_web = create_password_session_ok(&team.server, DEVICE_A).await;

    let (first_id, first_prop, first_original_hash) =
        propose_and_hold_rule_edit(&team, &sam_web, "Decline original hash", "Held edit one").await;
    assert_problem(
        web_post_with(
            &team.server,
            &sam_web,
            &decline_path(&first_prop),
            ("127.0.0.1", None, None),
            json!({"hash": "0".repeat(64), "text": "Wrong hash"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    let declined = web_post_with(
        &team.server,
        &sam_web,
        &decline_path(&first_prop),
        ("127.0.0.1", None, None),
        json!({"hash": first_original_hash, "text": "Declined from inbox"}),
    )
    .await;
    let declined = body(declined, StatusCode::OK).await;
    assert_eq!(declined["proposals"][0]["status"], "rejected");
    let after_first = read(&team.server, &team.sam, &first_id).await;
    assert!(after_first["proposals"][0].get("edited").is_none());

    let (second_id, second_prop, second_original_hash) =
        propose_and_hold_rule_edit(&team, &sam_web, "Decline held hash", "Held edit two").await;
    let second_held_hash = batch_proposal_hash(&team, &second_id, "&include_held_edits=true").await;
    assert_ne!(second_held_hash, second_original_hash);
    let declined = web_post_with(
        &team.server,
        &sam_web,
        &decline_path(&second_prop),
        ("127.0.0.1", None, Some("step-up")),
        json!({"hash": second_held_hash, "text": "Declined from step-up"}),
    )
    .await;
    let declined = body(declined, StatusCode::OK).await;
    assert_eq!(declined["proposals"][0]["status"], "rejected");
    team.server.stop().await;
}

async fn reworded_change(team: &RuleTeam) -> Value {
    let path = format!("{}/goals", namespace_space_path("team"));
    let goal = body(request(&team.server, &team.sam, Method::POST, &path, json!({"title":"Launch plan","outcome":"Ship the release","due":"2099-12-31","checks":[{"wording":"The export opens"}]})).await, StatusCode::CREATED).await;
    propose_reworded_change(team, &goal["id"]).await
}

async fn propose_reworded_change(team: &RuleTeam, goal_id: &Value) -> Value {
    let proposed = call(&team.server, &team.juno, "propose_goal_change", json!({"goal_id":goal_id,"version":1,"rationale":"Clarify the evidence","checks":[{"check":"C-1","wording":{"parts":[{"quoted":"Partners can open the export"}]}}]})).await;
    let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    read(&team.server, &team.sam, key).await
}

#[tokio::test]
async fn goal_change_wait_keeps_its_key_for_the_stepped_up_approval() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let req = reworded_change(&team).await;
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    let path = format!(
        "{}/goals/{}/approve",
        namespace_space_path("team"),
        req["target"]["id"].as_str().unwrap()
    );
    let key = Uuid::now_v7().to_string();
    let input = json!({"request":req["id"],"version":1,"due":"2099-12-30"});
    let wait = web_post_with(
        &team.server,
        &web,
        &path,
        ("127.0.0.1", Some(&key), None),
        input.clone(),
    )
    .await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    // A wait cannot bind this key to the first proposal the owner selected.
    let req = propose_reworded_change(&team, &req["target"]["id"]).await;
    let input = json!({"request":req["id"],"version":1,"due":"2099-12-30"});
    let wait = web_post_with(
        &team.server,
        &web,
        &path,
        ("127.0.0.1", Some(&key), Some("step-up")),
        input.clone(),
    )
    .await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    let wait: Value = wait.json().await.unwrap();
    let step = json!({"request":req["id"],"decision":"approve","version":1,"edit_hash":wait["review"]["edit_hash"],"password":TEST_PASSWORD});
    refuse_goal_step_up_shapes(&team.server, &web, &step).await;
    body(
        post_step_up(&team.server, &web, "127.0.0.1", None, step).await,
        StatusCode::CREATED,
    )
    .await;
    for _ in 0..2 {
        let approved = body(
            web_post_with(
                &team.server,
                &web,
                &path,
                ("127.0.0.1", Some(&key), Some("step-up")),
                input.clone(),
            )
            .await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(approved["terms"]["version"], 2);
        assert_eq!(approved["terms"]["deadline"], "2099-12-30");
    }
    team.server.stop().await;
}

#[tokio::test]
async fn token_claimant_keeps_bobs_name_when_sam_steps_up_and_confirms() {
    let team = RuleTeam::start(RuleMode::TokenStepUp).await;
    let created = bobs_personal_token(&team).await;
    let token = json!({"access_token":created["secret"]});
    let path = format!("{}/goals", namespace_space_path("team"));
    let goal = body(request(&team.server, &team.sam, Method::POST, &path,
        json!({"title":"Release","outcome":"Release works","due":"2099-12-31","checks":[{"wording":"It works"}]})).await, StatusCode::CREATED).await;
    let goal_path = format!("{path}/{}", goal["id"].as_str().unwrap());
    body(request(&team.server, &token, Method::POST, &format!("{goal_path}/checks/C-1/findings"),
        json!({"verdict":"pass","evidence":"https://ci.example.com/runs/1","wording_version":1})).await, StatusCode::CREATED).await;
    let goal = list_page(&team.server, &team.sam, &goal_path, &[]).await;
    let req = read(
        &team.server,
        &team.sam,
        goal["waiting"][0]["request"]["id"].as_str().unwrap(),
    )
    .await;
    let response = request(
        &team.server,
        &team.sam,
        Method::POST,
        &confirm_goal_path(&req),
        json!({"request":req["id"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let waiting: Value = response.json().await.unwrap();
    assert!(
        waiting.to_string().contains(
            "Only release-bot (bob's token) says C-1 passes, so confirming G-1 steps up."
        ),
        "{waiting}"
    );
    assert!(req.to_string().contains("release-bot (bob's token)"));
    assert_ne!(
        list_page(&team.server, &team.sam, &goal_path, &[]).await["state"],
        "achieved"
    );
    let web = create_password_session_ok(&team.server, DEVICE_A).await;
    confirm_claimed_goal(&team, &web, &req).await;
    let goal = list_page(&team.server, &team.sam, &goal_path, &[]).await;
    assert_eq!(goal["state"], "achieved");
    let check = &goal["checks"][0];
    assert!(
        check
            .to_string()
            .contains("release-bot (bob's token)'s evidence"),
        "{check}"
    );
    let owner_finding = check["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["independent"] == true && f["source"]["token"].is_null())
        .unwrap();
    assert_eq!(owner_finding["evidence"]["by"]["id"], created["id"]);
    team.server.stop().await;
}

async fn bobs_personal_token(team: &RuleTeam) -> Value {
    let browser = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    personal_tokens::token(
        &team.server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await
}

async fn refuse_goal_step_up_shapes(server: &Server, web: &Value, step: &Value) {
    for (field, value) in [
        ("hash", json!("abc")),
        ("proposal", json!(Uuid::now_v7().to_string())),
    ] {
        let mut mixed = step.clone();
        mixed[field] = value;
        assert_problem(
            post_step_up(server, web, "127.0.0.1", None, mixed).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let mut stale = step.clone();
    stale["version"] = json!(2);
    assert_problem(
        post_step_up(server, web, "127.0.0.1", None, stale).await,
        StatusCode::CONFLICT,
        "goal.version_changed",
    )
    .await;
}

fn confirm_goal_path(req: &Value) -> String {
    format!(
        "{}/goals/{}/confirm",
        namespace_space_path("team"),
        req["target"]["id"].as_str().unwrap()
    )
}

async fn confirm_claimed_goal(team: &RuleTeam, web: &Value, req: &Value) {
    let path = confirm_goal_path(req);
    let response = web_post_with(
        &team.server,
        web,
        &path,
        ("127.0.0.1", None, None),
        json!({"request":req["id"]}),
    )
    .await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    body(
        post_step_up(
            &team.server,
            web,
            "127.0.0.1",
            None,
            goal_step_up_body(req, Some(TEST_PASSWORD)),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let input = json!({"request":req["id"],"revision":preview["preview"][0]["revision"],"passes":["C-1"],"confirm":true});
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let answer = body(
            web_post_with(
                &team.server,
                web,
                &path,
                ("127.0.0.1", Some(&key), None),
                input.clone(),
            )
            .await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(answer["state"], "achieved");
    }
}

async fn create_gated_goal(team: &RuleTeam) -> Value {
    let path = format!("{}/goals", namespace_space_path("team"));
    let body_json = json!({
        "title": "Crew launch",
        "outcome": "Ship October launch",
        "due": "2099-12-31",
        "checks": [{"wording": "Order confirms"}],
        "gates": [{"wording": "Send the print order", "person": "bob"}]
    });
    body(
        request(&team.server, &team.sam, Method::POST, &path, body_json).await,
        StatusCode::CREATED,
    )
    .await
}

async fn ask_gated_approval(team: &RuleTeam, goal_id: &Value) -> (Value, Value, String) {
    let asked = call(
        &team.server,
        &team.juno,
        "ask_approval",
        json!({
            "space_id": team.server.space_id(),
            "goal_id": goal_id,
            "gate": "1",
            "action": "Send October print order",
            "values": [{"name": "Amount", "value": "$1,240"}]
        }),
    )
    .await;
    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    let req_id = asked["id"].as_str().unwrap().to_owned();
    let req_path = format!("{}/requests/{req_id}", namespace_space_path("team"));
    let req = web_page(&team.server, &bob_web, &req_path, &[]).await;
    let link = req["short_link"].as_str().unwrap();
    assert_eq!(asked["address"], link);
    assert!(
        req["step_up"]["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["operation"] == "approve_request" && d["requires_step_up"] == true)
    );
    (bob_web, req, req_path)
}

#[tokio::test]
async fn gate_approval_steps_up_and_same_key_applies() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let goal = create_gated_goal(&team).await;
    let (bob_web, req, req_path) = ask_gated_approval(&team, &goal["id"]).await;
    let req_id = req["id"].as_str().unwrap();
    let link = req["short_link"].as_str().unwrap();
    let key = Uuid::now_v7().to_string();
    let approve_url = format!("{req_path}/approve");
    let wait = web_post_with(
        &team.server,
        &bob_web,
        &approve_url,
        ("127.0.0.1", Some(&key), None),
        json!({"version": 1}),
    )
    .await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    let waiting: Value = wait.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["destination"], link);
    let detail = waiting["detail"].as_str().unwrap();
    assert!(detail.contains("G-1") && detail.contains(link), "{detail}");

    let pending = web_page(&team.server, &bob_web, &req_path, &[]).await;
    assert_eq!(pending["status"], "pending");

    let step = json!({"request": req_id, "decision": "approve", "password": TEST_PASSWORD});
    body(
        post_step_up(&team.server, &bob_web, "127.0.0.1", None, step).await,
        StatusCode::CREATED,
    )
    .await;

    let applied = body(
        web_post_with(
            &team.server,
            &bob_web,
            &approve_url,
            ("127.0.0.1", Some(&key), Some("step-up")),
            json!({"version": 1}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(applied["status"], "resolved");
    assert_eq!(applied["resolution"]["decision"], "approve_request");
    assert_eq!(applied["resolution"]["channel"], "on the web");
    team.server.stop().await;
}

#[tokio::test]
async fn plain_approval_without_gate_resolves_with_web_click_and_refuses_step_up() {
    let team = RuleTeam::start(RuleMode::StepUp).await;
    let goal = create_gated_goal(&team).await;
    let asked = call(
        &team.server,
        &team.harbor,
        "ask_approval",
        json!({
            "space_id": team.server.space_id(),
            "goal_id": goal["id"],
            "action": "Send November print order"
        }),
    )
    .await;
    let bob_web = create_password_session_for(&team.server, "bob", DEVICE_A).await;
    let req_id = asked["id"].as_str().unwrap();
    let req_path = format!("{}/requests/{req_id}", namespace_space_path("team"));
    let req = web_page(&team.server, &bob_web, &req_path, &[]).await;
    assert!(req["step_up"].is_null(), "{req}");

    let refused = post_step_up(
        &team.server,
        &bob_web,
        "127.0.0.1",
        None,
        json!({"request": req_id, "decision": "approve", "password": TEST_PASSWORD}),
    )
    .await;
    assert_problem(refused, StatusCode::NOT_FOUND, "not_found.generic").await;

    let approved = body(
        web_post_with(
            &team.server,
            &bob_web,
            &format!("{req_path}/approve"),
            ("127.0.0.1", None, None),
            json!({"version": 1}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(approved["status"], "resolved");
    team.server.stop().await;
}

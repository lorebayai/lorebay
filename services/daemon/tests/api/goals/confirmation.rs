use lorebay_testkit::MailStub;
use reqwest::header::HeaderMap;

use super::*;
use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{DEVICE_A, create_password_session_for, create_password_session_ok};
use crate::requests::inbox::{
    email_cfg, get_inbox, mail_contains, wait_for_inbox_update, wait_for_mail, without_bdi,
};
use crate::requests::person_requests::helpers::body;
use crate::requests::person_requests::{create_session_with_link, link_token, web_post_with};

#[tokio::test]
async fn proposal_relay_and_keyed_replay_work_without_achievement_requests() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let space = list_page(&server, &person, "/v1/namespaces/team/spaces/team", &[]).await;
    let goal = call(
        &server,
        &agent,
        "propose_goal",
        json!({"space_id":space["id"],"title":"Launch plan",
            "outcome":{"parts":[{"quoted":"Ship the release"}]},
            "checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],
            "due":"2099-12-31"}),
    )
    .await;
    let refused = call_error(
        &server,
        &agent,
        "approve_goal",
        json!({"goal_id":goal["id"],"version":1,"quote":"Approved",
            "idempotency_key":Uuid::now_v7()}),
    )
    .await;
    assert_eq!(refused["code"], "request.relay_not_allowed");
    let answer = json!({"goal_id":goal["id"],"version":1,"reason":"Not now",
        "quote":"Not now","idempotency_key":Uuid::now_v7()});
    let declined = call(&server, &agent, "decline_goal", answer.clone()).await;
    assert_eq!(declined["state"], "declined", "{declined}");
    let repeated = call(&server, &agent, "decline_goal", answer).await;
    assert_eq!(repeated["state"], declined["state"]);
    assert_eq!(repeated["revision"], declined["revision"]);
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "declined");
    server.stop().await;
}

#[tokio::test]
async fn round_spend_keeps_goal_confirmation_wait() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let mut terms = input();
    terms["budget"] = json!({"amount":1.0,"unit":"USD"});
    let goal = body(
        request(&server, &person, Method::POST, GOALS, terms).await,
        StatusCode::CREATED,
    )
    .await;
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    let round = call(
        &server,
        &agent,
        "add_round",
        json!({
            "goal_id":goal["id"], "headline":"Launch evidence and spend",
            "findings":[{"check_id":goal["terms"]["checks"][0]["id"],
                "verdict":"pass", "evidence":"https://ci.example.com/runs/1"}],
            "spend":{"amount":2,"unit":"USD","basis":"metered",
                "as_of":chrono::Utc::now().to_rfc3339()}
        }),
    )
    .await;
    assert_eq!(round["outcome"], "done", "{round}");
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(goal["confirmation"]["label"].is_string(), "{goal}");
    assert_eq!(goal["spend"]["total"]["amount"], 2.0);
    assert_eq!(goal["health"]["health"], "off_track");
    server.stop().await;
}

#[tokio::test]
async fn unread_not_yet_keeps_reason_after_another_agents_answer() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let path = format!("{GOALS}/G-1");
    let goal = list_page(&server, &person, &path, &[]).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    answer_goal_not_yet(&server, &web, "First review for Research").await;
    body(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{path}/release"),
            json!({"reason":"Hand off to Ledger"}),
        )
        .await,
        StatusCode::OK,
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
    call(
        &server,
        &second.tokens,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    body(
        request(&server, &person, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    answer_goal_not_yet(&server, &web, "Second review for Ledger").await;
    for (tokens, expected) in [
        (&agent, "First review for Research"),
        (&second.tokens, "Second review for Ledger"),
    ] {
        let read = call(&server, tokens, "get_goal", json!({"goal_id":goal["id"]})).await;
        let notices: Vec<_> = read["arrived"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["kind"] == "goal_not_yet")
            .collect();
        assert_eq!(notices.len(), 1, "{read}");
        assert!(notices[0].to_string().contains(expected), "{read}");
    }
    server.stop().await;
}

async fn answer_goal_not_yet(server: &Server, web: &Value, reason: &str) {
    let response = web_post_with(
        server,
        web,
        &format!("{GOALS}/G-1/not-yet"),
        ("127.0.0.1", None, Some("web")),
        json!({"reason":reason}),
    )
    .await;
    body(response, StatusCode::OK).await;
}

#[tokio::test]
async fn changed_evidence_invalidates_goal_confirmation_preview() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, mut pass) = claim_pass(&server, &person, &agent).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    let path = format!("{GOALS}/G-1/confirm");
    let preview = assert_problem(
        web_post_with(&server, &web, &path, headers, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    pass["evidence"] = json!("https://ci.example.com/runs/2");
    body(
        request(&server, &agent, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    record_goal_step_up(&server, &web, "G-1").await;
    let response = web_post_with(
        &server,
        &web,
        &path,
        headers,
        json!({"revision":preview["preview"][0]["revision"], "passes":["C-1"], "confirm":true}),
    )
    .await;
    assert_problem(response, StatusCode::CONFLICT, "goal.check_changed").await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["state"], "active");
    server.stop().await;
}

#[tokio::test]
async fn removing_check_file_invalidates_goal_confirmation_preview() {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let (server, person, _agent) = setup_on(without_achievement_requests().await).await;
    body(
        request(&server, &person, Method::POST, GOALS, input()).await,
        StatusCode::CREATED,
    )
    .await;
    let findings = format!("{GOALS}/G-1/checks/C-1/findings");
    let body_json = json!({
        "verdict": "pass", "wording_version": 1,
        "file": {"name": "sign-off.txt", "content": BASE64_STANDARD.encode(b"ok"), "encoding": "base64"}
    });
    let attached = body(
        request(&server, &person, Method::POST, &findings, body_json).await,
        StatusCode::CREATED,
    )
    .await;
    let file_key = attached["finding"]["evidence"]["file"]["key"]
        .as_str()
        .unwrap();
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    let confirm_path = format!("{GOALS}/G-1/confirm");
    let preview = assert_problem(
        web_post_with(&server, &web, &confirm_path, headers, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let file_path = format!("{}/files/{file_key}", GOALS.trim_end_matches("/goals"));
    body(
        request(
            &server,
            &person,
            Method::DELETE,
            &file_path,
            json!({"confirm": true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let stale = web_post_with(
        &server,
        &web,
        &confirm_path,
        headers,
        json!({"revision": preview["preview"][0]["revision"], "confirm": true}),
    )
    .await;
    assert_problem(stale, StatusCode::CONFLICT, "goal.check_changed").await;
    server.stop().await;
}

#[tokio::test]
async fn not_yet_stands_after_surface_turns_on() {
    not_yet_stands_across_surface_change(false).await;
}

#[tokio::test]
async fn not_yet_stands_after_surface_turns_off() {
    not_yet_stands_across_surface_change(true).await;
}

async fn not_yet_stands_across_surface_change(released: bool) {
    let server = Server::configured(|config| {
        config["release"]["achievement_requests"] = json!(released);
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
    claim_pass(&server, &person, &agent).await;
    let path = format!("{GOALS}/G-1");
    let not_yet = format!("{path}/not-yet");
    let confirm = format!("{path}/confirm");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("web"));
    let input = json!({"reason":"Review is incomplete"});
    let response = web_post_with(&server, &web, &not_yet, headers, input).await;
    body(response, StatusCode::OK).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["achievement_requests"] = json!(!released);
    })
    .await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let response = web_post_with(&server, &web, &confirm, headers, json!({})).await;
    assert_problem(response, StatusCode::CONFLICT, "goal.not_ready").await;
    let goal = list_page(&server, &person, &path, &[]).await;
    let input = json!({"version":goal["terms"]["version"],"title":"Release review"});
    let response = request(&server, &person, Method::PATCH, &path, input).await;
    let edited = body(response, StatusCode::OK).await;
    assert_eq!(
        edited["confirmation"]["not_yet"]["reason"],
        "Review is incomplete"
    );
    let goal = list_page(&server, &person, &path, &[]).await;
    assert_eq!(goal["confirmation"], edited["confirmation"]);
    let waiting = list_page(&server, &person, GOALS, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"], json!([]));
    let requests = "/v1/namespaces/team/requests";
    let waiting = list_page(&server, &person, requests, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn old_request_not_yet_stays_hidden_after_goal_wait_loses_pass() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let path = format!("{GOALS}/G-1");
    let not_yet = format!("{path}/not-yet");
    let headers = ("127.0.0.1", None, Some("web"));
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let response = web_post_with(
        &server,
        &web,
        &not_yet,
        headers,
        json!({"reason":"First review"}),
    )
    .await;
    body(response, StatusCode::OK).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["achievement_requests"] = json!(false);
    })
    .await;
    let response = request(&server, &person, Method::POST, &findings, pass.clone()).await;
    body(response, StatusCode::CREATED).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let response = web_post_with(
        &server,
        &web,
        &not_yet,
        headers,
        json!({"reason":"Second review"}),
    )
    .await;
    body(response, StatusCode::OK).await;
    let response = request(&server, &person, Method::POST, &findings, pass).await;
    body(response, StatusCode::CREATED).await;
    let fail = json!({"verdict":"fail","wording_version":1,"note":"Review failed"});
    let response = request(&server, &person, Method::POST, &findings, fail).await;
    body(response, StatusCode::CREATED).await;
    let goal = list_page(&server, &person, &path, &[]).await;
    assert!(goal["confirmation"].is_null(), "{goal}");
    server.stop().await;
}

#[tokio::test]
async fn pending_achievement_is_decided_after_surface_turns_off() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["achievement_requests"] = json!(false);
    })
    .await;
    body(
        request(&server, &person, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let path = format!("{GOALS}/G-1/confirm");
    let headers = ("127.0.0.1", None, Some("step-up"));
    let preview = assert_problem(
        web_post_with(&server, &web, &path, headers, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    body(
        web_post_with(
            &server,
            &web,
            &path,
            headers,
            json!({"revision":preview["preview"][0]["revision"],"confirm":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["state"], "achieved");
    assert!(goal["confirmation"].is_null(), "{goal}");
    let waiting = list_page(
        &server,
        &person,
        "/v1/namespaces/team/requests",
        &[("view", "waiting")],
    )
    .await;
    assert_eq!(waiting["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn goal_confirmation_supersedes_answered_request_after_surface_turns_off() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let path = format!("{GOALS}/G-1/not-yet");
    let headers = ("127.0.0.1", None, Some("step-up"));
    body(
        web_post_with(
            &server,
            &web,
            &path,
            headers,
            json!({"reason":"First review"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["achievement_requests"] = json!(false);
    })
    .await;
    body(
        request(&server, &person, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(goal["confirmation"]["label"].is_string(), "{goal}");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    body(
        web_post_with(
            &server,
            &web,
            &path,
            headers,
            json!({"reason":"Second review"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["confirmation"]["not_yet"]["reason"], "Second review");
    server.stop().await;
}

#[tokio::test]
async fn answering_achievement_after_surface_turns_on_clears_goal_wait() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    body(
        web_post_with(
            &server,
            &web,
            &format!("{GOALS}/G-1/not-yet"),
            ("127.0.0.1", None, Some("step-up")),
            json!({"reason":"Review again"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let waiting = list_page(&server, &person, GOALS, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"], json!([]), "{waiting}");
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["confirmation"]["not_yet"]["reason"], "Review again");
    server.stop().await;
}

#[tokio::test]
async fn goal_step_up_replays_after_confirmation() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    body(
        request(&server, &person, Method::POST, GOALS, input()).await,
        StatusCode::CREATED,
    )
    .await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let web = create_session_with_link(&server, Some(link_token(&goal["short_link"]))).await;
    let key = Uuid::now_v7().to_string();
    let input = json!({"space":"team","goal":"G-1","decision":"confirm"});
    let path = "/v1/namespaces/team/step-ups";
    let headers = ("127.0.0.1", Some(key.as_str()), None);
    let proof = body(
        web_post_with(&server, &web, path, headers, input.clone()).await,
        StatusCode::CREATED,
    )
    .await;
    let confirmed = body(
        web_post_with(
            &server,
            &web,
            &format!("{GOALS}/G-1/confirm"),
            ("127.0.0.1", None, Some("step-up")),
            json!({"revision":goal["revision"],"passes":["C-1"],"confirm":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(confirmed["state"], "achieved");
    let replayed = body(
        web_post_with(&server, &web, path, headers, input.clone()).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(replayed["id"], proof["id"]);
    let mut changed = input.clone();
    changed["goal"] = json!("G-2");
    assert_problem(
        web_post_with(&server, &web, path, headers, changed).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    assert_problem(
        web_post_with(&server, &web, path, ("127.0.0.1", None, None), input).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn old_request_not_yet_stays_hidden_after_goal_wait_loses_pass_without_second_not_yet() {
    let (server, person, agent) = setup().await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let path = format!("{GOALS}/G-1");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    answer_goal_not_yet(&server, &web, "First review").await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["achievement_requests"] = json!(false);
    })
    .await;
    body(
        request(&server, &person, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    let fail = json!({"verdict":"fail","wording_version":1,"note":"Review failed"});
    body(
        request(&server, &person, Method::POST, &findings, fail).await,
        StatusCode::CREATED,
    )
    .await;
    let goal = list_page(&server, &person, &path, &[]).await;
    assert!(goal["confirmation"].is_null(), "{goal}");
    server.stop().await;
}

async fn setup_hosted_goal_owner(
    released_requests: bool,
) -> (Server, TestIssuer, MailStub, Value, String, Value, Value) {
    let (issuer, stub) = (
        TestIssuer::start().await.unwrap(),
        MailStub::start().await.unwrap(),
    );
    let (stub_url, iss) = (stub.base_url().unwrap(), issuer.settings());
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |c| {
        email_cfg(c, &iss, &stub_url, Some("2s"));
        c["release"]["achievement_requests"] = json!(released_requests);
    })
    .await;
    let alice = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    let jwt = issuer
        .sign(&json!({"sub":"sam-ready-sub","email":"sam@example.com","email_verified":true}))
        .unwrap();
    let prof = server.hosted_profile(&jwt).await.unwrap();
    let id = prof["id"].as_str().unwrap();
    link_org(&server, id, "sam", "owner").await.unwrap();
    let sam = json!({"access_token": jwt, "hosted": true});
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().unwrap().to_owned();
    let members_path = format!("/v1/namespaces/team/spaces/{slug}/members");
    for person in ["sam", "bob"] {
        body(
            request(
                &server,
                &alice,
                Method::POST,
                &members_path,
                json!({"person": person, "role": "contributor"}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
    }
    let quill = authorize_for(&server, &alice, "Quill").await;
    let scout = authorize_for(&server, &bob, "Scout").await;
    (server, issuer, stub, sam, slug, quill, scout)
}

async fn post_as(server: &Server, caller: &Value, path: &str, body_json: Value) -> Response {
    let token = caller["access_token"].as_str().unwrap();
    if caller.get("hosted").is_some() {
        server
            .internal(Method::POST, path, "127.0.0.1")
            .bearer_auth(token)
            .json(&body_json)
            .send()
            .await
            .unwrap()
    } else {
        request(server, caller, Method::POST, path, body_json).await
    }
}

async fn create_goal_with_checks(
    server: &Server,
    owner: &Value,
    slug: &str,
    checks: usize,
) -> Value {
    let list: Vec<_> = (1..=checks)
        .map(|n| json!({"wording": format!("Check {n} is verified")}))
        .collect();
    let path = format!("/v1/namespaces/team/spaces/{slug}/goals");
    let body_json = json!({
        "title": "Launch plan",
        "outcome": "The team can use the release",
        "checks": list,
        "due": "2099-12-31",
    });
    body(
        post_as(server, owner, &path, body_json).await,
        StatusCode::CREATED,
    )
    .await
}

async fn record_pass(server: &Server, caller: &Value, slug: &str, check: &str) {
    let path = format!("/v1/namespaces/team/spaces/{slug}/goals/G-1/checks/{check}/findings");
    let pass =
        json!({"verdict":"pass","wording_version":1,"evidence":"https://ci.example.com/runs/1"});
    body(
        post_as(server, caller, &path, pass).await,
        StatusCode::CREATED,
    )
    .await;
}

async fn goal_ready_arrivals(server: &Server, agent: &Value, goal_id: &str) -> Vec<Value> {
    let read = call(server, agent, "get_goal", json!({"goal_id": goal_id})).await;
    read["arrived"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["kind"] == "goal_ready")
        .cloned()
        .collect()
}

async fn assert_ready_inbox_and_digest(
    server: &Server,
    stub: &MailStub,
    before: usize,
    (bearer, short_link, expected): (&str, &str, &str),
) {
    let page = wait_for_inbox_update(server, bearer, "/v1/namespaces/team/inbox", |item| {
        item["text"] == expected
    })
    .await
    .unwrap();
    let item = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["text"] == expected)
        .unwrap();
    assert_eq!(item["kind"], "goal");
    assert_eq!(item["short_link"], short_link);
    let detail = get_inbox(
        server,
        bearer,
        &format!("/v1/namespaces/team/inbox/{}", item["id"].as_str().unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(detail["action"]["url"], short_link);
    assert_eq!(detail["records"][0]["key"], "G-1");
    assert_eq!(detail["records"][0]["kind"], "goal");
    assert_eq!(detail["records"][0]["title"], "Launch plan");
    assert_eq!(detail["records"][0]["short_link"], short_link);
    let mail_has = |m: &lorebay_testkit::RecordedMail, needle: &str| {
        m.text.as_deref().is_some_and(|t| t.contains(needle))
            && m.html
                .as_deref()
                .is_some_and(|h| without_bdi(h).replace("&#39;", "'").contains(needle))
    };
    let digest = wait_for_mail(stub, before, "act.example.com", "sam@example.com", |m| {
        mail_has(m, expected)
    })
    .await
    .unwrap();
    assert!(mail_contains(&digest, short_link));
    let non_digest: Vec<_> = stub
        .messages()
        .into_iter()
        .skip(before)
        .filter(|m| m.to.as_deref() == Some("sam@example.com") && !mail_has(m, "What's new"))
        .collect();
    assert!(non_digest.is_empty(), "{non_digest:?}");
}

async fn wait_for_later_goal_ready(
    server: &Server,
    sam: &Value,
    scout: &Value,
    slug: &str,
) -> Value {
    let later = create_goal_with_checks(server, sam, slug, 1).await;
    call(server, scout, "join_goal", json!({"goal_id": later["id"]})).await;
    let path = format!("/v1/namespaces/team/spaces/{slug}/goals/G-2/checks/C-1/findings");
    body(
        post_as(
            server,
            scout,
            &path,
            json!({"verdict":"pass", "wording_version":1,
            "evidence":"https://ci.example.com/runs/2"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    wait_for_inbox_update(
        server,
        sam["access_token"].as_str().unwrap(),
        "/v1/namespaces/team/inbox",
        |item| item["kind"] == "goal" && item["record_key"] == "G-2",
    )
    .await
    .unwrap()
}

async fn wait_for_later_space_update(server: &Server, sam: &Value) -> Value {
    let alice = login(server, TEST_USERNAME).await;
    let space = create_space(server, &alice, "Release review").await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/members",
        space["slug"].as_str().unwrap()
    );
    body(
        request(
            server,
            &alice,
            Method::POST,
            &path,
            json!({"person":"sam", "role":"contributor"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    wait_for_inbox_update(
        server,
        sam["access_token"].as_str().unwrap(),
        "/v1/namespaces/team/inbox",
        |item| item["kind"] == "space" && item["space"]["id"] == space["id"],
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn ready_update_and_sentence_once_on_independent_passes() {
    let (server, _issuer, stub, sam, slug, quill, scout) = setup_hosted_goal_owner(false).await;
    let goal = create_goal_with_checks(&server, &sam, &slug, 3).await;
    let goal_id = goal["id"].as_str().unwrap();
    let short_link = goal["short_link"].as_str().unwrap();
    call(&server, &quill, "pursue_goal", json!({"goal_id": goal_id})).await;
    call(&server, &scout, "join_goal", json!({"goal_id": goal_id})).await;
    for check in ["C-1", "C-2"] {
        record_pass(&server, &sam, &slug, check).await;
    }
    let before = stub.messages().len();
    record_pass(&server, &scout, &slug, "C-3").await;
    let expected = "G-1 Launch plan: All 3 checks pass · confirm it's achieved · Annual plans";
    let bearer = sam["access_token"].as_str().unwrap();
    assert_ready_inbox_and_digest(&server, &stub, before, (bearer, short_link, expected)).await;
    let notices = goal_ready_arrivals(&server, &quill, goal_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0]["words"],
        format!(
            "All 3 checks of G-1 pass independently. sam confirms it's achieved, or answers Not yet, at {short_link}."
        )
    );
    record_pass(&server, &scout, &slug, "C-1").await;
    let page_after = wait_for_later_goal_ready(&server, &sam, &scout, &slug).await;
    let updates: Vec<_> = page_after["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["text"] == expected)
        .collect();
    assert_eq!(updates.len(), 1, "{updates:?}");
    assert!(
        goal_ready_arrivals(&server, &quill, goal_id)
            .await
            .is_empty()
    );
    server.stop().await;
}

#[tokio::test]
async fn ready_update_flags_claimed_pass_without_sentence() {
    let (server, _issuer, _stub, sam, slug, quill, _scout) = setup_hosted_goal_owner(false).await;
    let goal = create_goal_with_checks(&server, &sam, &slug, 1).await;
    let goal_id = goal["id"].as_str().unwrap();
    call(&server, &quill, "pursue_goal", json!({"goal_id": goal_id})).await;
    record_pass(&server, &quill, &slug, "C-1").await;
    let expected =
        "G-1 Launch plan: Quill says 1 check passes · review it to confirm · Annual plans";
    let bearer = sam["access_token"].as_str().unwrap();
    wait_for_inbox_update(&server, bearer, "/v1/namespaces/team/inbox", |item| {
        item["text"] == expected
    })
    .await
    .unwrap();
    assert!(
        goal_ready_arrivals(&server, &quill, goal_id)
            .await
            .is_empty()
    );
    server.stop().await;
}

#[tokio::test]
async fn not_yet_then_new_independent_pass_tells_again() {
    let (server, _issuer, _stub, sam, slug, quill, scout) = setup_hosted_goal_owner(false).await;
    let goal = create_goal_with_checks(&server, &sam, &slug, 1).await;
    let goal_id = goal["id"].as_str().unwrap();
    let short_link = goal["short_link"].as_str().unwrap();
    call(&server, &quill, "pursue_goal", json!({"goal_id": goal_id})).await;
    call(&server, &scout, "join_goal", json!({"goal_id": goal_id})).await;
    record_pass(&server, &scout, &slug, "C-1").await;
    let notices = goal_ready_arrivals(&server, &quill, goal_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0]["words"],
        format!(
            "The check of G-1 passes independently. sam confirms it's achieved, or answers Not yet, at {short_link}."
        )
    );
    let expected = "G-1 Launch plan: The check passes · confirm it's achieved · Annual plans";
    let bearer = sam["access_token"].as_str().unwrap();
    let first_page = wait_for_inbox_update(&server, bearer, "/v1/namespaces/team/inbox", |item| {
        item["text"] == expected
    })
    .await
    .unwrap();
    let first_id = first_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["text"] == expected)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let not_yet = format!("/v1/namespaces/team/spaces/{slug}/goals/G-1/not-yet");
    let mut headers = HeaderMap::new();
    headers.insert("Lorebay-Channel", "web".parse().unwrap());
    let res = server
        .internal(Method::POST, &not_yet, "127.0.0.1")
        .bearer_auth(sam["access_token"].as_str().unwrap())
        .headers(headers)
        .json(&json!({"reason": "Need another check"}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    record_pass(&server, &scout, &slug, "C-1").await;
    let second_page = wait_for_inbox_update(&server, bearer, "/v1/namespaces/team/inbox", |item| {
        item["text"] == expected && item["id"] != first_id
    })
    .await
    .unwrap();
    let count = second_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["text"] == expected)
        .count();
    assert_eq!(count, 2, "{second_page}");
    let again = goal_ready_arrivals(&server, &quill, goal_id).await;
    assert_eq!(again.len(), 1, "{again:?}");
    server.stop().await;
}

#[tokio::test]
async fn unread_ready_notice_is_replaced_after_not_yet_and_new_pass() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let goal = create_goal_with_checks(&server, &person, "team", 1).await;
    let goal_id = goal["id"].as_str().unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    record_pass(&server, &person, "team", "C-1").await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    answer_goal_not_yet(&server, &web, "Need another check").await;
    record_pass(&server, &person, "team", "C-1").await;
    let read = call(&server, &agent, "get_goal", json!({"goal_id": goal_id})).await;
    let items = read["arrived"]["items"].as_array().unwrap();
    let ready: Vec<_> = items
        .iter()
        .filter(|item| item["kind"] == "goal_ready")
        .collect();
    assert_eq!(ready.len(), 1, "{read}");
    assert!(
        items.iter().any(|item| item["kind"] == "goal_not_yet"
            && item["words"]
                .as_str()
                .is_some_and(|words| words.contains("Need another check"))),
        "{read}"
    );
    assert!(
        goal_ready_arrivals(&server, &agent, goal_id)
            .await
            .is_empty()
    );
    server.stop().await;
}

#[tokio::test]
async fn unread_ready_notice_uses_current_checks_after_removal() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let goal = create_goal_with_checks(&server, &person, "team", 2).await;
    let goal_id = goal["id"].as_str().unwrap();
    let short_link = goal["short_link"].as_str().unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id": goal_id})).await;
    for check in ["C-1", "C-2"] {
        record_pass(&server, &person, "team", check).await;
    }
    body(
        request(
            &server,
            &person,
            Method::PATCH,
            &format!("{GOALS}/G-1"),
            json!({"version":1,"remove":["C-2"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let changed = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(changed["checks"].as_array().unwrap().len(), 1);
    let notices = goal_ready_arrivals(&server, &agent, goal_id).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0]["words"],
        format!(
            "The check of G-1 passes independently. alice confirms it's achieved, or answers Not yet, at {short_link}."
        )
    );
    server.stop().await;
}

#[tokio::test]
async fn released_gives_neither_update_nor_sentence() {
    let (server, _issuer, _stub, sam, slug, quill, scout) = setup_hosted_goal_owner(true).await;
    let goal = create_goal_with_checks(&server, &sam, &slug, 1).await;
    let goal_id = goal["id"].as_str().unwrap();
    call(&server, &quill, "pursue_goal", json!({"goal_id": goal_id})).await;
    call(&server, &scout, "join_goal", json!({"goal_id": goal_id})).await;
    record_pass(&server, &scout, &slug, "C-1").await;
    let page = wait_for_later_space_update(&server, &sam).await;
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["kind"] != "goal"),
        "{page}"
    );
    assert!(
        goal_ready_arrivals(&server, &quill, goal_id)
            .await
            .is_empty()
    );
    server.stop().await;
}

#[tokio::test]
async fn claimed_goal_wait_respects_step_up_setting() {
    for served in [false, true] {
        let server = Server::configured(|config| {
            config["release"]["achievement_requests"] = json!(false);
            config["release"]["step_up"] = json!(served);
        })
        .await;
        let (server, person, agent) = setup_on(server).await;
        claim_pass(&server, &person, &agent).await;
        let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
        let web = create_password_session_ok(&server, DEVICE_A).await;
        let response = web_post_with(
            &server,
            &web,
            &format!("{GOALS}/G-1/confirm"),
            ("127.0.0.1", None, Some("web")),
            json!({"revision":goal["revision"],"passes":["C-1"],"confirm":true}),
        )
        .await;
        let status = response.status();
        let waiting: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::ACCEPTED, "{waiting}");
        assert_eq!(waiting["destination"].is_string(), served, "{waiting}");
        let detail = waiting["detail"].as_str().unwrap();
        assert!(detail.contains("Research agent"), "{detail}");
        if !served {
            assert!(detail.contains("C-1"), "{detail}");
        }
        server.stop().await;
    }
}

#[tokio::test]
async fn owner_confirms_on_the_goal_link_without_a_request() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let waiting = list_page(&server, &person, GOALS, &[("view", "waiting")]).await;
    assert_eq!(waiting["items"][0]["key"], "G-1");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    let path = format!("{GOALS}/G-1/confirm");
    let response = web_post_with(&server, &web, &path, headers, json!({})).await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let check = &preview["preview"][0]["checks"][0];
    assert_eq!(check["key"], "C-1");
    assert!(
        check["evidence"]
            .to_string()
            .contains("https://ci.example.com/runs/1")
    );
    let input = json!({"revision":preview["preview"][0]["revision"], "confirm":true});
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = web_post_with(
            &server,
            &web,
            &path,
            ("127.0.0.1", Some(&key), Some("step-up")),
            input.clone(),
        )
        .await;
        let status = response.status();
        let goal: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{goal}");
        assert_eq!(goal["state"], "achieved");
        assert!(
            goal["finished"]["words"]
                .as_str()
                .unwrap()
                .contains("confirmed by")
        );
    }
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(goal["state"], "achieved");
    assert!(goal["confirmation"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn owner_answers_not_yet_without_a_request() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass.clone())
        .await
        .error_for_status()
        .unwrap();
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    for reason in ["The EU page is missing", "The EU page is still missing"] {
        let response = web_post_with(
            &server,
            &web,
            &format!("{GOALS}/G-1/not-yet"),
            headers,
            json!({"reason":reason}),
        )
        .await;
        let status = response.status();
        let answer: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["confirmation"]["not_yet"]["reason"], reason);
        let response = web_post_with(
            &server,
            &web,
            &format!("{GOALS}/G-1/confirm"),
            headers,
            json!({}),
        )
        .await;
        assert_problem(response, StatusCode::CONFLICT, "goal.not_ready").await;
        request(&server, &person, Method::POST, &findings, pass.clone())
            .await
            .error_for_status()
            .unwrap();
    }
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(goal["confirmation"]["label"].is_string());
    let read = call(&server, &agent, "get_goal", json!({"goal_id":goal["id"]})).await;
    let notices: Vec<_> = read["arrived"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "goal_not_yet")
        .collect();
    assert_eq!(notices.len(), 1, "{read}");
    assert!(
        notices[0]
            .to_string()
            .contains("The EU page is still missing")
    );
    server.stop().await;
}

#[tokio::test]
async fn owner_confirms_claimed_passes_with_a_goal_step_up() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let second: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":second["id"]}),
    )
    .await;
    call(&server, &agent, "add_finding", json!({"goal_id":second["id"],"check_id":second["terms"]["checks"][0]["id"],"verdict":"pass","evidence":"https://ci.example.com/runs/2"})).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    let path = format!("{GOALS}/G-1/confirm");
    let response = web_post_with(&server, &web, &path, headers, json!({})).await;
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let input =
        json!({"revision":preview["preview"][0]["revision"], "passes":["C-1"], "confirm":true});
    for goal in [None, Some("G-2"), Some("G-1")] {
        if let Some(goal) = goal {
            record_goal_step_up(&server, &web, goal).await;
        }
        let response = web_post_with(&server, &web, &path, headers, input.clone()).await;
        let status = response.status();
        let answer: Value = response.json().await.unwrap();
        if goal == Some("G-1") {
            assert_eq!(status, StatusCode::OK, "{answer}");
            assert_eq!(answer["state"], "achieved");
        } else {
            assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
            assert_eq!(answer["outcome"], "waiting");
            assert!(answer.get("request_id").is_none());
            assert!(answer["short_link"].as_str().unwrap().contains("/g/"));
        }
    }
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(
        read["terms"]["checks"][0]
            .to_string()
            .contains("checked this"),
        "{read}"
    );
    server.stop().await;
}

async fn record_goal_step_up(server: &Server, web: &Value, goal: &str) {
    let proof = body(
        web_post_with(
            server,
            web,
            "/v1/namespaces/team/step-ups",
            ("127.0.0.1", None, None),
            json!({"goal":goal,"space":"team","decision":"confirm","password":TEST_PASSWORD}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert!(proof.get("request").is_none());
    assert!(proof["goal"].is_string());
}

#[tokio::test]
async fn agents_cannot_decide_without_achievement_requests() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let other = authorize_for(&server, &person, "Scout").await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    for agent in [&agent, &other] {
        for tool in ["confirm_goal", "not_yet_goal"] {
            let mut input = json!({"goal_id":goal["id"]});
            if tool == "not_yet_goal" {
                input["reason"] = json!("Later");
            }
            let refusal = call_error(&server, agent, tool, input).await;
            assert_eq!(refusal["code"], "caller.person_only", "{refusal}");
        }
        for (action, input) in [
            ("confirm", json!({})),
            ("not-yet", json!({"reason":"Later"})),
        ] {
            for path in [
                format!("{GOALS}/G-1/{action}"),
                format!("{GOALS}/G-999/{action}"),
                format!("/v1/namespaces/team/spaces/missing/goals/G-1/{action}"),
            ] {
                let key = Uuid::now_v7().to_string();
                let response =
                    send(&server, agent, (Method::POST, &path, &key), input.clone()).await;
                assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
            }
        }
    }
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "active");
    assert_eq!(read["confirmation"], goal["confirmation"]);
    server.stop().await;
}

#[tokio::test]
async fn web_session_caller_decides_without_a_request() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass.clone())
        .await
        .error_for_status()
        .unwrap();
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("web"));
    let response = web_post_with(
        &server,
        &web,
        &format!("{GOALS}/G-1/not-yet"),
        headers,
        json!({"reason":"The release needs a review"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{GOALS}/G-1/confirm");
    let preview = assert_problem(
        web_post_with(&server, &web, &path, headers, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let response = web_post_with(
        &server,
        &web,
        &path,
        headers,
        json!({"revision":preview["preview"][0]["revision"],"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let read = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read["state"], "achieved");
    server.stop().await;
}

#[tokio::test]
async fn waiting_goal_does_not_turn_at_risk_without_achievement_requests() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let goal = body(
        request(&server, &person, Method::POST, GOALS, input()).await,
        StatusCode::CREATED,
    )
    .await;
    call(
        &server,
        &agent,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    request(
        &server,
        &agent,
        Method::POST,
        &format!("{GOALS}/G-1/release"),
        json!({"reason":"Needs the owner"}),
    )
    .await
    .error_for_status()
    .unwrap();
    age_released_goal(&server, &person).await;
    let path = format!("{GOALS}/G-1");
    let before = list_page(&server, &person, &path, &[]).await;
    assert_eq!(before["health"]["health"], "at_risk");
    let findings = format!("{path}/checks/C-1/findings");
    let pass =
        json!({"wording_version":1,"verdict":"pass","evidence":"https://ci.example.com/runs/1"});
    let finding = body(
        request(&server, &person, Method::POST, &findings, pass).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(finding["check"]["state"], "passed");
    let waiting = list_page(&server, &person, &path, &[]).await;
    assert_ne!(waiting["health"]["health"], "at_risk", "{waiting}");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, Some("step-up"));
    let response = web_post_with(
        &server,
        &web,
        &format!("{path}/not-yet"),
        headers,
        json!({"reason":"Review is incomplete"}),
    )
    .await;
    let answer: Value = response.json().await.unwrap();
    assert_eq!(answer["health"]["health"], "at_risk", "{answer}");
    server.stop().await;
}

async fn age_released_goal(server: &Server, person: &Value) {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    let db = server.open_database().await;
    let old = (chrono::Utc::now() - chrono::TimeDelta::days(2)).fixed_offset();
    for (table, column) in [
        ("space_goal", "active_since"),
        ("space_goal_pursuit", "started_at"),
        ("space_goal_pursuit", "ended_at"),
    ] {
        let update = Query::update()
            .table(Alias::new(table))
            .value(Alias::new(column), old)
            .to_owned();
        db.execute(&update).await.unwrap();
    }
    request(
        server,
        person,
        Method::PATCH,
        &format!("{GOALS}/G-1"),
        json!({"version":1,"title":"Release review"}),
    )
    .await
    .error_for_status()
    .unwrap();
}

#[tokio::test]
async fn goal_step_up_refuses_another_owner_or_independent_pass() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["achievement_requests"] = json!(false)
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let body = json!({"goal":"G-1","space":"team","decision":"confirm","password":"wrong"});
    let response = web_post_with(
        &server,
        &bob,
        "/v1/namespaces/team/step-ups",
        ("127.0.0.1", None, None),
        body.clone(),
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let response = web_post_with(
        &server,
        &bob,
        "/v1/namespaces/bob/step-ups",
        ("127.0.0.1", None, None),
        body.clone(),
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let response = web_post_with(
        &server,
        &web,
        "/v1/namespaces/team/step-ups",
        ("127.0.0.1", None, None),
        body,
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn off_page_not_yet_persists_a_legacy_goals_synced_wait() {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let db = server.open_database().await;
    // An already-passed goal from before goal-backed confirmation has no saved wait.
    let mut update = Query::update();
    update.table(Alias::new("space_goal"));
    update
        .value(Alias::new("confirmation_state"), Option::<String>::None)
        .value(Alias::new("confirmation_head"), Option::<String>::None)
        .value(Alias::new("confirmation_claimed"), Option::<i32>::None)
        .value(Alias::new("confirmation_version"), Option::<i64>::None);
    db.execute(&update).await.unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{GOALS}/G-1/not-yet"),
        json!({"reason":"Later"}),
    )
    .await;
    let status = response.status();
    let waiting: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::ACCEPTED, "{waiting}");
    assert!(waiting.get("request_id").is_none());
    let goals = list_page(&server, &person, GOALS, &[("view", "waiting")]).await;
    assert_eq!(goals["items"][0]["key"], "G-1");
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    assert!(goal["confirmation"]["label"].is_string(), "{goal}");
    server.stop().await;
}

#[tokio::test]
async fn goal_link_sign_in_steps_up_once_without_a_request() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    claim_pass(&server, &person, &agent).await;
    let goal = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let web = create_session_with_link(&server, Some(link_token(&goal["short_link"]))).await;
    let key = Uuid::now_v7().to_string();
    let input = json!({"space":"team","goal":"G-1","decision":"confirm"});
    let path = "/v1/namespaces/team/step-ups";
    let mut ids = Vec::new();
    for _ in 0..2 {
        let proof = body(
            web_post_with(
                &server,
                &web,
                path,
                ("127.0.0.1", Some(&key), None),
                input.clone(),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(proof["goal"], goal["id"]);
        ids.push(proof["id"].clone());
    }
    assert_eq!(ids[0], ids[1]);
    let response = web_post_with(&server, &web, path, ("127.0.0.1", None, None), input).await;
    assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    server.stop().await;
}

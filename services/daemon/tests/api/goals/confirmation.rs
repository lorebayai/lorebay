use super::*;
use crate::helpers::{
    DEVICE_A, create_password_session_for, create_password_session_ok, preview_confirmation,
};

use crate::requests::person_requests::helpers::{body, requests_path};
use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;
use crate::requests::person_requests::{create_session_with_link, link_token, web_post_with};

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
async fn goal_link_sign_in_steps_up_once_without_a_request() {
    let server = Server::configured(|config| {
        config["release"]["achievement_requests"] = json!(false);
        config["sign_in"]["fresh_for"] = json!("0s");
    })
    .await;
    let (server, person, agent) = setup_on(server).await;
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

#[tokio::test]
async fn not_yet_check_selection_survives_readback_replay_voiding_and_refusals() {
    assert_direct_goal_not_yet_check_lifecycle().await;
    assert_achievement_not_yet_check_lifecycle().await;
}

async fn assert_direct_goal_not_yet_check_lifecycle() {
    let (server, person, agent) = setup_on(without_achievement_requests().await).await;
    let (findings, pass) = claim_pass(&server, &person, &agent).await;
    request(&server, &person, Method::POST, &findings, pass)
        .await
        .error_for_status()
        .unwrap();
    let g1 = list_page(&server, &person, &format!("{GOALS}/G-1"), &[]).await;
    let c1_id = g1["terms"]["checks"][0]["id"].as_str().unwrap();
    assert_direct_not_yet_refusals(&server, &person).await;
    assert_direct_not_yet_save_and_clear(
        &server,
        &person,
        &findings,
        (c1_id, g1["revision"].as_i64().unwrap()),
    )
    .await;
    server.stop().await;
}

async fn assert_direct_not_yet_refusals(server: &Server, person: &Value) {
    for body in [
        json!({"reason": "   ", "check": "C-1"}),
        json!({"reason": "Later", "check": "C-99"}),
    ] {
        let res = request(
            server,
            person,
            Method::POST,
            &format!("{GOALS}/G-1/not-yet"),
            body,
        )
        .await;
        assert_problem(res, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    }
}

async fn assert_direct_not_yet_save_and_clear(
    server: &Server,
    person: &Value,
    findings: &str,
    (c1_id, revision): (&str, i64),
) {
    let web = create_password_session_ok(server, DEVICE_A).await;
    let headers = ("127.0.0.1", None, None);
    let saved = web_post_with(
        server,
        &web,
        &format!("{GOALS}/G-1/not-yet"),
        headers,
        json!({"reason": "Needs CI rerun", "check": "C-1", "revision": revision}),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    for read in [
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await,
        list_page(server, person, GOALS, &[]).await["items"][0].clone(),
    ] {
        assert_eq!(read["confirmation"]["not_yet"]["check_id"], c1_id, "{read}");
    }
    request(
        server,
        person,
        Method::POST,
        findings,
        json!({"verdict": "pass", "evidence": "https://ci.example.com/runs/rerun", "wording_version": 1}),
    )
    .await
    .error_for_status()
    .unwrap();
    let cleared = web_post_with(
        server,
        &web,
        &format!("{GOALS}/G-1/not-yet"),
        headers,
        json!({"reason": "General hold"}),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    assert!(
        list_page(server, person, &format!("{GOALS}/G-1"), &[]).await["confirmation"]["not_yet"]
            ["check_id"]
            .is_null()
    );
}

async fn assert_achievement_not_yet_check_lifecycle() {
    let (server, owner, _pursuer) = setup().await;
    let relay = authorize_claude_agent(&server, &owner, "Relay").await;
    let goal: Value = request(
        &server,
        &owner,
        Method::POST,
        GOALS,
        json!({
            "title": "Launch plan",
            "outcome": "Ready",
            "checks": [{"wording": "C1"}, {"wording": "C2"}],
            "due": "2099-12-31"
        }),
    )
    .await
    .json()
    .await
    .unwrap();
    let goal_id = goal["id"].as_str().unwrap();
    let check1_id = goal["terms"]["checks"][0]["id"].as_str().unwrap();
    let check2_id = goal["terms"]["checks"][1]["id"].as_str().unwrap();
    for key in ["C-1", "C-2"] {
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{GOALS}/G-1/checks/{key}/findings"),
            json!({"verdict": "pass", "evidence": "https://ci.example.com/runs/1", "wording_version": 1}),
        )
        .await
        .error_for_status()
        .unwrap();
    }
    let waiting = list_page(&server, &owner, &format!("{GOALS}/G-1"), &[]).await;
    let req_id = waiting["waiting"][0]["request"]["id"].as_str().unwrap();
    let req_key = waiting["waiting"][0]["request"]["key"].as_str().unwrap();
    assert_relayed_not_yet_replay_and_void(
        &server,
        &owner,
        &relay,
        (goal_id, check1_id, check2_id, req_id, req_key),
    )
    .await;
    server.stop().await;
}

async fn assert_relayed_not_yet_replay_and_void(
    server: &Server,
    owner: &Value,
    relay: &Value,
    (goal_id, check1_id, check2_id, req_id, req_key): (&str, &str, &str, &str, &str),
) {
    let ny_args = json!({
        "goal_id": goal_id,
        "request": req_key,
        "check_id": check1_id,
        "reason": "Re-verify C1",
        "quote": "Please re-verify C1.",
        "idempotency_key": Uuid::now_v7()
    });
    assert_eq!(
        call(server, relay, "not_yet_goal", ny_args.clone()).await["confirmation"]["not_yet"]["check_id"],
        check1_id
    );
    assert_eq!(
        call(server, relay, "not_yet_goal", ny_args).await["confirmation"]["not_yet"]["check_id"],
        check1_id
    );
    let changed_replay = request(
        server,
        owner,
        Method::POST,
        &format!("{GOALS}/G-1/not-yet"),
        json!({"request": req_key, "reason": "Re-verify C1", "check": check2_id}),
    )
    .await;
    assert_problem(
        changed_replay,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
    assert_void_clears_not_yet_check(server, owner, req_id, req_key).await;
}

async fn assert_void_clears_not_yet_check(
    server: &Server,
    owner: &Value,
    req_id: &str,
    req_key: &str,
) {
    let reqs = requests_path();
    let resolved = list_page(server, owner, &format!("{reqs}/{req_id}"), &[]).await;
    body(
        request(
            server,
            owner,
            Method::POST,
            &format!("{reqs}/{req_id}/not-me"),
            json!({"decision": resolved["resolution"]["not_me"]["decision"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        list_page(server, owner, &format!("{GOALS}/G-1"), &[]).await["waiting"][0]["request"]["id"],
        req_id
    );
    let owner_web = create_password_session_ok(server, DEVICE_A).await;
    let no_check = web_post_with(
        server,
        &owner_web,
        &format!("{GOALS}/G-1/not-yet"),
        ("127.0.0.1", None, None),
        json!({"request": req_key, "reason": "Wait on launch"}),
    )
    .await;
    assert_eq!(no_check.status(), StatusCode::OK);
    assert!(
        list_page(server, owner, &format!("{GOALS}/G-1"), &[]).await["confirmation"]["not_yet"]
            ["check_id"]
            .is_null()
    );
}

#[tokio::test]
async fn confirmed_reached_goal_records_released_pursuing_agent_receipt() {
    let (server, person, agent) = setup().await;
    let g1: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    let pursued = call(&server, &agent, "pursue_goal", json!({"goal_id": g1["id"]})).await;
    let agent_id = pursued["pursuer"]["agent"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let confirmed =
        confirm_passed_goal(&server, &person, "G-1", "https://ci.example.com/runs/1").await;
    assert_eq!(confirmed["finished"]["released_agent"]["id"], agent_id);
    assert!(confirmed["pursuer"].is_null());
    assert!(
        confirmed["finished"]["words"]
            .as_str()
            .unwrap()
            .starts_with("Reached ")
    );

    let _g2: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    confirm_passed_goal(&server, &person, "G-2", "https://ci.example.com/runs/2").await;
    let g3: Value = request(&server, &person, Method::POST, GOALS, input())
        .await
        .json()
        .await
        .unwrap();
    call(&server, &agent, "pursue_goal", json!({"goal_id": g3["id"]})).await;
    let drop_path = format!("{GOALS}/G-3/drop");
    let confirmation = preview_confirmation(
        &server,
        &person,
        Method::POST,
        &drop_path,
        json!({"reason": "Canceled"}),
    )
    .await;
    request(
        &server,
        &person,
        Method::POST,
        &drop_path,
        json!({"reason": "Canceled", "confirm": true, "confirmation": confirmation}),
    )
    .await
    .error_for_status()
    .unwrap();
    assert_released_agent_reads(&server, &person, &agent_id).await;
    server.stop().await;
}

async fn confirm_passed_goal(server: &Server, person: &Value, key: &str, ev: &str) -> Value {
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/{key}/checks/C-1/findings"),
        json!({"verdict": "pass", "evidence": ev, "wording_version": 1}),
    )
    .await
    .error_for_status()
    .unwrap();
    let preview = assert_problem(
        request(
            server,
            person,
            Method::POST,
            &format!("{GOALS}/{key}/confirm"),
            json!({}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    request(
        server,
        person,
        Method::POST,
        &format!("{GOALS}/{key}/confirm"),
        json!({"revision": preview["preview"][0]["revision"], "confirm": true}),
    )
    .await
    .error_for_status()
    .unwrap()
    .json()
    .await
    .unwrap()
}

async fn assert_released_agent_reads(server: &Server, person: &Value, agent_id: &str) {
    let read1 = list_page(server, person, &format!("{GOALS}/G-1"), &[]).await;
    assert_eq!(read1["finished"]["released_agent"]["id"], agent_id);
    assert!(read1["pursuer"].is_null());
    let listed = list_page(server, person, GOALS, &[("view", "finished")]).await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(
        items.iter().find(|g| g["key"] == "G-1").unwrap()["finished"]["released_agent"]["id"],
        agent_id
    );
    assert!(
        items.iter().find(|g| g["key"] == "G-2").unwrap()["finished"]["released_agent"].is_null()
    );
    assert!(
        items.iter().find(|g| g["key"] == "G-3").unwrap()["finished"]["released_agent"].is_null()
    );
}

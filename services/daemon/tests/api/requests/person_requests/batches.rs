use chrono::{Duration, Utc};
use reqwest::{Method, StatusCode};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, assert_problem, authorize_for, call,
    create_password_session_ok, create_space, list_page, login, namespace_space_path, request,
    web_page,
};
use crate::idempotency;
use crate::knowledge::helpers::{by_key as knowledge_by_key, read as read_knowledge, seed};
use crate::tasks::helpers::space_member;

use super::helpers::{
    body, by_key, change_entry, entry, knowledge_path, read, setup, setup_team, submit,
    submit_path, with_task,
};
use super::step_ups::web_post_with;

#[tokio::test]
async fn entry_removal_settles_only_parents_with_no_pending_proposals() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let decider = login(&server, "bob").await;
    let first = super::helpers::seed(&server, &owner, "Removed").await;
    let second = super::helpers::seed(&server, &owner, "Surviving").await;
    let mut parents = Vec::new();
    for mode in ["stale", "resolved", "pending"] {
        let parent = submit_stale_parent(&server, &agent, (&first, &second), mode).await;
        if mode == "resolved" {
            let child = &parent["proposals"][1];
            super::decline_code(
                &server,
                &decider,
                child,
                json!({"hash":child["hash"],"reason":"not_needed"}),
            )
            .await;
        }
        parents.push((mode, parent));
    }
    super::helpers::delete_entry(&server, &owner, first["key"].as_str().unwrap()).await;
    let mut statuses = Vec::new();
    for (mode, parent) in parents {
        let result = read(&server, &owner, parent["key"].as_str().unwrap()).await;
        statuses.push((
            json!(mode),
            result["status"].clone(),
            result["proposals"][0]["status"].clone(),
            result["decided_by"].clone(),
        ));
    }
    assert_eq!(
        statuses,
        vec![
            (json!("stale"), json!("stale"), json!("stale"), Value::Null),
            (
                json!("resolved"),
                json!("resolved"),
                json!("stale"),
                json!("bob")
            ),
            (
                json!("pending"),
                json!("pending"),
                json!("stale"),
                Value::Null
            ),
        ]
    );
}

async fn submit_stale_parent(
    server: &Server,
    agent: &Value,
    (first, second): (&Value, &Value),
    mode: &str,
) -> Value {
    let mut proposals = vec![
        json!({"action":"change","version":1,"target_key":first["key"],"content":"Proposed","rationale":"Improve the guide"}),
    ];
    if mode != "stale" {
        proposals.push(json!({"action":"change","version":1,"target_key":second["key"],"content":"Sibling","rationale":"Improve the guide"}));
    }
    let batch = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":proposals}),
    )
    .await;
    assert_eq!(batch.status(), StatusCode::CREATED);
    let batch = batch.json::<Value>().await.unwrap();
    batch["requests"][0].clone()
}

fn view_proposal_path(proposal_id: &str) -> String {
    format!("{}/proposals/{proposal_id}/view", knowledge_path())
}

fn proposed(name: &str) -> Value {
    json!({"action": "create", "path": name, "summary": "Summary", "content": "Content", "rationale": "Improve the guide"})
}

#[tokio::test]
async fn view_knowledge_counts_batch_and_resets_on_revision() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":[proposed("One"), proposed("Two"), proposed("Three")]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let batch = response.json::<Value>().await.unwrap();
    let parent = &batch["requests"][0];
    let proposals = parent["proposals"].as_array().unwrap();
    let (p0, p1) = (&proposals[0], &proposals[1]);
    let (p0_id, p0_hash) = (p0["id"].as_str().unwrap(), p0["hash"].as_str().unwrap());

    let listed_before = list_page(
        &server,
        &owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(listed_before["items"][0]["viewed_count"], "0 of 3 viewed");
    assert_eq!(listed_before["items"][0]["proposals"][0]["viewed"], false);

    let (first_view, _replay_key) = idempotency::replay(
        &server,
        &owner,
        (Method::POST, &view_proposal_path(p0_id)),
        (json!({"hash": p0_hash}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(first_view["outcome"], "done");
    assert_eq!(first_view["proposal"]["viewed"], true);
    assert_eq!(first_view["batch"], json!({"viewed": 1, "of": 3}));

    let second_view = body(
        request(
            &server,
            &owner,
            Method::POST,
            &view_proposal_path(p1["id"].as_str().unwrap()),
            json!({"hash": p1["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(second_view["batch"], json!({"viewed": 2, "of": 3}));

    assert_view_resets_after_revision(&server, &owner, &agent, (parent, p0_id, p0_hash)).await;
    assert_added_request_schema(&server).await;
    server.stop().await;
}

async fn assert_view_resets_after_revision(
    server: &Server,
    owner: &Value,
    agent: &Value,
    (parent, p0_id, p0_hash): (&Value, &str, &str),
) {
    let revised = body(
        request(
            server,
            agent,
            Method::POST,
            &format!("{}/revisions", by_key(parent["key"].as_str().unwrap())),
            json!({"proposal_id": p0_id, "summary": "Updated summary", "rationale": "Clarify"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let listed_after_revise = list_page(
        server,
        owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(
        listed_after_revise["items"][0]["viewed_count"],
        "1 of 3 viewed"
    );
    assert_eq!(
        listed_after_revise["items"][0]["proposals"][0]["viewed"],
        false
    );

    let stale_view = assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &view_proposal_path(p0_id),
            json!({"hash": p0_hash}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    assert!(
        stale_view["proposal"]["difference"].is_array(),
        "{stale_view}"
    );

    let third_view = body(
        request(
            server,
            owner,
            Method::POST,
            &view_proposal_path(p0_id),
            json!({"hash": revised["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(third_view["batch"], json!({"viewed": 2, "of": 3}));
}

async fn setup_team_batch_for_view(
    with_eve: bool,
) -> (Server, Value, Value, Value, Option<Value>, Value, Value) {
    let mut users = vec![
        ("alice", TEST_PASSWORD),
        ("bob", TEST_PASSWORD),
        ("carol", TEST_PASSWORD),
    ];
    if with_eve {
        users.push(("eve", TEST_PASSWORD));
    }
    let server = Server::configured_with_users(&users, |_| {}).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let carol_add = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/members", namespace_space_path("team")),
        json!({"person": "carol", "role": "viewer"}),
    )
    .await;
    assert_eq!(carol_add.status(), StatusCode::CREATED);
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let eve = if with_eve {
        Some(login(&server, "eve").await)
    } else {
        None
    };
    let entry = seed(&server, &owner, "Rule").await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &submit_path(),
        json!({
            "proposals": [
                proposed("Plain"),
                {"action":"change","target_key":entry["key"],"version":1,"rule":true,"rationale":"Rule"}
            ]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let batch = response.json::<Value>().await.unwrap();
    (server, owner, bob, carol, eve, agent, batch)
}

#[tokio::test]
async fn view_knowledge_refuses_agent_and_non_approver() {
    let (server, owner, bob, carol, eve, agent, batch) = setup_team_batch_for_view(true).await;
    let eve = eve.unwrap();
    let proposals = batch["requests"][0]["proposals"].as_array().unwrap();
    let (plain, rule) = (&proposals[0], &proposals[1]);

    for (caller, target, expected_status, expected_code) in [
        (&agent, plain, StatusCode::FORBIDDEN, "caller.person_only"),
        (
            &carol,
            plain,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        ),
        (&bob, rule, StatusCode::FORBIDDEN, "access.role_not_allowed"),
        (&eve, plain, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_problem(
            request(
                &server,
                caller,
                Method::POST,
                &view_proposal_path(target["id"].as_str().unwrap()),
                json!({"hash": target["hash"]}),
            )
            .await,
            expected_status,
            expected_code,
        )
        .await;
    }

    let listed = list_page(
        &server,
        &owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(listed["items"][0]["viewed_count"], "0 of 2 viewed");
    server.stop().await;
}

#[tokio::test]
async fn get_request_counts_proposals_viewed() {
    let (server, owner, bob, carol, _, agent, batch) = setup_team_batch_for_view(false).await;
    let req_key = batch["requests"][0]["key"].as_str().unwrap();

    let viewer_read = read(&server, &carol, req_key).await;
    assert_eq!(viewer_read["proposals"][0]["viewed"], false);
    assert_eq!(viewer_read["proposals"][1]["viewed"], false);
    let owner_list_after_viewer = list_page(
        &server,
        &owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(
        owner_list_after_viewer["items"][0]["viewed_count"],
        "0 of 2 viewed"
    );

    let bob_read = read(&server, &bob, req_key).await;
    assert_eq!(bob_read["proposals"][0]["viewed"], true);
    assert_eq!(bob_read["proposals"][1]["viewed"], false);
    let bob_list = list_page(
        &server,
        &bob,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(bob_list["items"][0]["viewed_count"], "1 of 1 viewed");

    let owner_read = read(&server, &owner, req_key).await;
    assert_eq!(owner_read["proposals"][0]["viewed"], true);
    assert_eq!(owner_read["proposals"][1]["viewed"], true);
    let owner_list = list_page(
        &server,
        &owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    assert_eq!(owner_list["items"][0]["viewed_count"], "2 of 2 viewed");

    let attached = seed(&server, &owner, "With file").await;
    let attach = request(
        &server,
        &owner,
        Method::POST,
        &format!(
            "{}/attach",
            knowledge_by_key(attached["key"].as_str().unwrap())
        ),
        json!({"version": 1, "name": "note.txt", "encoding": "utf-8", "content": "hello"}),
    )
    .await;
    assert_eq!(attach.status(), StatusCode::CREATED);
    let delete_request = submit(
        &server,
        &agent,
        json!({"action": "delete", "version": 2, "target_key": attached["key"], "rationale": "Obsolete"}),
    )
    .await;
    let delete_read = read(&server, &owner, delete_request["key"].as_str().unwrap()).await;
    assert_eq!(delete_read["proposals"][0]["viewed"], true);
    server.stop().await;
}

#[tokio::test]
async fn view_knowledge_refuses_outdated_proposal() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let proposal_request = submit(
        &server,
        &agent,
        json!({"action": "delete", "version": 1, "target_key": entry["key"], "rationale": "Obsolete"}),
    )
    .await;
    let proposal = &proposal_request["proposals"][0];
    change_entry(
        &server,
        &owner,
        entry["key"].as_str().unwrap(),
        json!({"summary": "Updated summary"}),
    )
    .await;

    assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &view_proposal_path(proposal["id"].as_str().unwrap()),
            json!({"hash": proposal["hash"]}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    assert_eq!(
        read(&server, &owner, proposal_request["key"].as_str().unwrap()).await["proposals"][0]["viewed"],
        false
    );
    server.stop().await;
}

fn approve_proposal_path(proposal_id: &str) -> String {
    format!("{}/proposals/{proposal_id}/approve", knowledge_path())
}

#[tokio::test]
async fn approve_all_refuses_until_caller_viewed_each() {
    let (server, owner, bob, _, eve, agent, batch) = setup_team_batch_for_view(true).await;
    let eve = eve.unwrap();
    let req_key = batch["requests"][0]["key"].as_str().unwrap();
    let p0 = &batch["requests"][0]["proposals"][0];
    let p0_id = p0["id"].as_str().unwrap();

    // Another person's view does not satisfy the caller's viewed gate.
    read(&server, &bob, req_key).await;
    assert_batch_not_viewed(&server, &owner, p0_id, (0, 2)).await;
    body(
        request(
            &server,
            &owner,
            Method::POST,
            &view_proposal_path(p0_id),
            json!({"hash": p0["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_batch_not_viewed(&server, &owner, p0_id, (1, 2)).await;

    let after_refusal = read(&server, &owner, req_key).await;
    assert_eq!(after_refusal["status"], "pending");
    assert_eq!(after_refusal["proposals"][0]["status"], "pending");
    assert_eq!(after_refusal["proposals"][1]["status"], "pending");

    assert_approve_all_refusals(&server, (&owner, &agent, &eve), p0).await;
    server.stop().await;
}

async fn assert_batch_not_viewed(
    server: &Server,
    caller: &Value,
    proposal_id: &str,
    (viewed, of): (u64, u64),
) {
    let problem = assert_problem(
        request(
            server,
            caller,
            Method::POST,
            &approve_proposal_path(proposal_id),
            json!({"all": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.batch_not_viewed",
    )
    .await;
    assert_eq!(problem["viewed"], viewed);
    assert_eq!(problem["of"], of);
}

async fn assert_approve_all_refusals(
    server: &Server,
    (owner, agent, eve): (&Value, &Value, &Value),
    p0: &Value,
) {
    let p0_id = p0["id"].as_str().unwrap();
    for (caller, status, code) in [
        (agent, StatusCode::FORBIDDEN, "caller.person_only"),
        (eve, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_problem(
            request(
                server,
                caller,
                Method::POST,
                &approve_proposal_path(p0_id),
                json!({"all": true}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
    for payload in [
        json!({"all": true, "hash": p0["hash"]}),
        json!({"all": true, "quote": "Approve"}),
        json!({"all": true, "edit": {"summary": "Edited"}}),
    ] {
        assert_problem(
            request(
                server,
                owner,
                Method::POST,
                &approve_proposal_path(p0_id),
                payload,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

#[tokio::test]
async fn approve_all_approves_viewed_and_leaves_others_open() {
    let server =
        Server::configured_with_users(&[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)], |_| {})
            .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let entry = seed(&server, &owner, "Rule").await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let batch = submit_team_batch(&server, &agent, &entry).await;
    let req_key = batch["requests"][0]["key"].as_str().unwrap();
    let proposals = batch["requests"][0]["proposals"].as_array().unwrap();
    let (p0_id, p1_id) = (
        proposals[0]["id"].as_str().unwrap(),
        proposals[1]["id"].as_str().unwrap(),
    );

    read(&server, &bob, req_key).await;
    let response = request(
        &server,
        &bob,
        Method::POST,
        &approve_proposal_path(p0_id),
        json!({"all": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let approved = response.json::<Value>().await.unwrap();
    assert_eq!(approved["outcome"], "done");
    assert_eq!(approved["approved"], json!([p0_id, p1_id]));
    assert_eq!(approved["left_out"], json!([]));
    assert_eq!(approved["request"]["status"], "pending");
    assert_eq!(approved["request"]["proposals"][0]["status"], "approved");
    assert_eq!(approved["request"]["proposals"][1]["status"], "approved");
    assert_eq!(approved["request"]["proposals"][2]["status"], "pending");

    let closed = super::decline_code(
        &server,
        &owner,
        &proposals[2],
        json!({"hash": proposals[2]["hash"], "reason": "not_needed"}),
    )
    .await;
    assert_eq!(closed["status"], "resolved");
    server.stop().await;
}

async fn submit_team_batch(server: &Server, agent: &Value, entry: &Value) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({
            "proposals": [
                proposed("Plain one"),
                proposed("Plain two"),
                {"action": "change", "target_key": entry["key"], "version": 1, "rule": true, "rationale": "Rule"}
            ]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

#[tokio::test]
async fn approve_all_answers_partly_done_naming_left_out() {
    let (server, owner) = setup().await;
    let outdated_entry = seed(&server, &owner, "Outdated").await;
    let deleted_entry = seed(&server, &owner, "Gone").await;
    let rule_entry = seed(&server, &owner, "Rule").await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let batch = submit_mixed_batch(
        &server,
        &agent,
        (&outdated_entry, &deleted_entry, &rule_entry),
    )
    .await;
    let proposals = batch["requests"][0]["proposals"].as_array().unwrap();
    let (p_kept, p_outdated, p_stale, p_rule) =
        (&proposals[0], &proposals[1], &proposals[2], &proposals[3]);
    let p_kept_id = p_kept["id"].as_str().unwrap();

    change_entry(
        &server,
        &owner,
        outdated_entry["key"].as_str().unwrap(),
        json!({"summary": "Changed concurrently"}),
    )
    .await;
    super::helpers::delete_entry(&server, &owner, deleted_entry["key"].as_str().unwrap()).await;

    // Only p_kept is viewed; the gate waits on p_rule too, not on p_outdated or p_stale.
    view_one(&server, &owner, p_kept).await;
    assert_batch_not_viewed(&server, &owner, p_kept_id, (1, 2)).await;

    view_one(&server, &owner, p_rule).await;
    let partly = replay_approve_all(&server, &owner, p_kept_id).await;
    assert_partly_done_result(&partly, p_kept_id, (p_outdated, p_stale, p_rule));

    assert_outdated_only_refuses(&server, &owner, &agent).await;
    assert_rule_only_refuses(&server, &owner, &agent).await;
    server.stop().await;
}

async fn replay_approve_all(server: &Server, caller: &Value, proposal_id: &str) -> Value {
    let key = Uuid::now_v7().to_string();
    let path = approve_proposal_path(proposal_id);
    let first = idempotency::send(
        server,
        caller,
        (Method::POST, &path, &key),
        json!({"all": true}),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let first = first.json::<Value>().await.unwrap();
    let repeated = idempotency::send(
        server,
        caller,
        (Method::POST, &path, &key),
        json!({"all": true}),
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated = repeated.json::<Value>().await.unwrap();
    assert_eq!(repeated, first);
    first
}

fn assert_partly_done_result(
    partly: &Value,
    p_kept_id: &str,
    (p_outdated, p_stale, p_rule): (&Value, &Value, &Value),
) {
    assert_eq!(partly["outcome"], "partly_done");
    assert_eq!(partly["approved"], json!([p_kept_id]));
    assert_eq!(
        partly["left_out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| (&item["proposal_id"], &item["code"]))
            .collect::<Vec<_>>(),
        vec![
            (&p_outdated["id"], &json!("knowledge.proposal_out_of_date")),
            (&p_stale["id"], &json!("knowledge.proposal_stale")),
            (&p_rule["id"], &json!("knowledge.step_up_required")),
        ]
    );
    assert_eq!(
        partly["left_out"][2]["message"],
        "Approve this Rule change on the step-up page."
    );
    assert_eq!(partly["request"]["status"], "pending");
    assert_eq!(partly["request"]["proposals"][0]["status"], "approved");
    assert_eq!(partly["request"]["proposals"][3]["status"], "pending");
}

async fn submit_mixed_batch(
    server: &Server,
    agent: &Value,
    (outdated, deleted, rule): (&Value, &Value, &Value),
) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({
            "proposals": [
                proposed("Kept"),
                {"action": "change", "target_key": outdated["key"], "version": 1, "summary": "Proposed summary", "rationale": "Edit"},
                {"action": "change", "target_key": deleted["key"], "version": 1, "content": "Stale", "rationale": "Edit"},
                {"action": "change", "target_key": rule["key"], "version": 1, "rule": true, "rationale": "Rule"}
            ]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

async fn view_one(server: &Server, caller: &Value, proposal: &Value) {
    body(
        request(
            server,
            caller,
            Method::POST,
            &view_proposal_path(proposal["id"].as_str().unwrap()),
            json!({"hash": proposal["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
}

async fn assert_outdated_only_refuses(server: &Server, owner: &Value, agent: &Value) {
    let outdated_only = seed(server, owner, "OnlyOutdated").await;
    let batch = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({"proposals": [{"action": "change", "target_key": outdated_only["key"], "version": 1, "summary": "Proposed", "rationale": "Edit"}]}),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let p_id = batch["requests"][0]["proposals"][0]["id"].as_str().unwrap();
    change_entry(
        server,
        owner,
        outdated_only["key"].as_str().unwrap(),
        json!({"summary": "Updated"}),
    )
    .await;
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &approve_proposal_path(p_id),
            json!({"all": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
}

async fn assert_rule_only_refuses(server: &Server, owner: &Value, agent: &Value) {
    let rule_only = seed(server, owner, "OnlyRule").await;
    let rule_batch = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({"proposals": [{"action": "change", "target_key": rule_only["key"], "version": 1, "rule": true, "rationale": "Rule"}]}),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let rule_prop = &rule_batch["requests"][0]["proposals"][0];
    let rule_prop_id = rule_prop["id"].as_str().unwrap();
    view_one(server, owner, rule_prop).await;
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &approve_proposal_path(rule_prop_id),
            json!({"all": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.step_up_required",
    )
    .await;
}

#[tokio::test]
async fn approve_all_refuses_contributor_on_own_party_batch() {
    let server =
        Server::configured_with_users(&[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)], |_| {})
            .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob writer").await;
    let response = request(
        &server,
        &bob_agent,
        Method::POST,
        &submit_path(),
        json!({"proposals": [proposed("Bob one"), proposed("Bob two")]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let batch = response.json::<Value>().await.unwrap();
    let p0_id = batch["requests"][0]["proposals"][0]["id"].as_str().unwrap();

    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &approve_proposal_path(p0_id),
            json!({"all": true}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn approve_all_replay_keeps_path_taken_left_out_message() {
    let (server, owner) = setup().await;
    let moved = seed(&server, &owner, "Guide/Source").await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &submit_path(),
        json!({
            "proposals": [
                {"action": "change", "target_key": moved["key"], "version": 1, "path": "Guide/Target", "rationale": "Move"},
                {"action": "create", "path": "Guide/Target", "summary": "Summary", "content": "Content", "rationale": "Create"}
            ]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let batch = response.json::<Value>().await.unwrap();
    let req_key = batch["requests"][0]["key"].as_str().unwrap();
    let proposals = batch["requests"][0]["proposals"].as_array().unwrap();
    let p_move_id = proposals[0]["id"].as_str().unwrap();
    let p_create_id = proposals[1]["id"].as_str().unwrap();

    read(&server, &owner, req_key).await;
    let result = replay_approve_all(&server, &owner, p_move_id).await;
    assert_eq!(result["outcome"], "partly_done");
    assert_eq!(result["approved"], json!([p_create_id]));
    assert_eq!(result["left_out"][0]["proposal_id"], p_move_id);
    assert_eq!(result["left_out"][0]["code"], "knowledge.path_taken");
    assert!(
        result["left_out"][0]["message"]
            .as_str()
            .unwrap()
            .contains("waiting for review"),
        "{result}"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_all_requires_browser_click_after_not_me() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let mut proposal_body = proposed("Reopened guide");
    proposal_body["rationale"] = json!("Improve the guide");
    let pending = submit(&server, &harbor, with_task(proposal_body, &task)).await;
    let req_id = pending["id"].as_str().unwrap();
    let req_key = pending["key"].as_str().unwrap();
    let p_id = pending["proposals"][0]["id"].as_str().unwrap();

    decline_by_agent(
        &server,
        &juno,
        &pending["proposals"][0],
        "Decline proposal.",
    )
    .await;
    let declined = read(&server, &sam, req_key).await;
    let decision = declined["resolution"]["not_me"]["decision"].clone();
    body(
        request(
            &server,
            &sam,
            Method::POST,
            &format!("{}/not-me", by_key(req_key)),
            json!({"decision": decision}),
        )
        .await,
        StatusCode::OK,
    )
    .await;

    read(&server, &sam, req_key).await;
    let non_browser = request(
        &server,
        &sam,
        Method::POST,
        &approve_proposal_path(p_id),
        json!({"all": true}),
    )
    .await;
    assert_eq!(non_browser.status(), StatusCode::ACCEPTED);
    let waiting: Value = non_browser.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["request_id"], req_id);
    assert!(
        waiting["destination"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/requests/{req_key}")),
        "{waiting}"
    );
    assert_eq!(read(&server, &sam, req_key).await["status"], "pending");

    let sam_web = create_password_session_ok(&server, DEVICE_A).await;
    let approved = web_approve_all(&server, &sam_web, p_id).await;
    assert_eq!(approved["approved"], json!([p_id]));
    assert_eq!(approved["request"]["status"], "resolved");
    server.stop().await;
}

#[tokio::test]
async fn approve_all_reopens_declined_delete_under_due_not_me_hold() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let target = seed(&server, &sam, "Retire guide").await;
    let delete_proposal = json!({
        "action": "delete",
        "target_key": target["key"],
        "version": 1,
        "rationale": "Remove obsolete guide"
    });
    let pending = submit(&server, &harbor, with_task(delete_proposal, &task)).await;
    let req_id = pending["id"].as_str().unwrap();
    let req_key = pending["key"].as_str().unwrap();
    let p_id = pending["proposals"][0]["id"].as_str().unwrap();

    let sam_web = create_password_session_ok(&server, DEVICE_A).await;
    web_page(&server, &sam_web, &by_key(req_key), &[]).await;
    decline_by_agent(&server, &juno, &pending["proposals"][0], "Keep guide.").await;
    let declined = web_page(&server, &sam_web, &by_key(req_key), &[]).await;
    let decision = declined["resolution"]["not_me"]["decision"].clone();
    body(
        web_post_with(
            &server,
            &sam_web,
            &format!("{}/not-me", by_key(req_key)),
            ("127.0.0.1", None, None),
            json!({"decision": decision, "hold": true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    backdate_request_hold(&server, req_id).await;

    let approved = web_approve_all(&server, &sam_web, p_id).await;
    assert_eq!(approved["approved"], json!([p_id]));
    assert_eq!(approved["request"]["status"], "resolved");
    assert_eq!(
        entry(&server, &sam, target["key"].as_str().unwrap()).await["state"],
        "removed"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_all_publishes_and_removes_entry_files_with_rollback_isolation() {
    let users = [
        ("alice", TEST_PASSWORD),
        ("bob", TEST_PASSWORD),
        ("carol", TEST_PASSWORD),
    ];
    let server = Server::configured_with_users(&users, |_| {}).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{}/members", namespace_space_path("team")),
            json!({"person": "carol", "role": "viewer"}),
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    let (bob, carol) = (login(&server, "bob").await, login(&server, "carol").await);
    let guide = seed(&server, &owner, "Guide").await;
    seed(&server, &owner, "Taken").await;
    let guide_key = guide["key"].as_str().unwrap();

    // Attaching a file via batch approval records it on the entry version so it is readable.
    let first = attach_by_contributor(&server, &bob, guide_key, 1, "first.txt").await;
    approve_all_single(&server, &owner, &first["requests"][0]).await;
    let after_first = read_knowledge(&server, &owner, &knowledge_by_key(guide_key)).await;
    assert_eq!(after_first["files"].as_array().unwrap().len(), 1);
    assert_eq!(after_first["files"][0]["name"], "first.txt");

    let second = attach_by_contributor(&server, &bob, guide_key, 2, "second.txt").await;
    let second_id = second["file"]["id"].as_str().unwrap();
    let second_key = second["file"]["key"].as_str().unwrap();
    approve_all_single(&server, &owner, &second["requests"][0]).await;

    assert_batch_file_removal_and_snapshot(&server, (&owner, &bob), guide_key, second_id).await;
    assert_refused_attach_rollback(&server, (&owner, &bob, &carol), guide_key).await;
    assert_refused_remove_rollback(
        &server,
        (&owner, &bob, &carol),
        guide_key,
        (second_id, second_key),
    )
    .await;
    server.stop().await;
}

async fn assert_batch_file_removal_and_snapshot(
    server: &Server,
    (owner, bob): (&Value, &Value),
    guide_key: &str,
    kept_file_id: &str,
) {
    let remove_req = body(
        request(
            server,
            bob,
            Method::PATCH,
            &knowledge_by_key(guide_key),
            json!({"version": 3, "files": [kept_file_id]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    approve_all_single(server, owner, &remove_req).await;
    let after_remove = read_knowledge(server, owner, &knowledge_by_key(guide_key)).await;
    assert_eq!(after_remove["files"].as_array().unwrap().len(), 1);
    assert_eq!(after_remove["files"][0]["id"], kept_file_id);

    let check_req = body(
        request(
            server,
            bob,
            Method::PATCH,
            &knowledge_by_key(guide_key),
            json!({"version": 4, "summary": "Verify snapshot"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let listed = list_page(
        server,
        owner,
        &format!("{}/proposals", knowledge_path()),
        &[],
    )
    .await;
    let check_files = listed["items"][0]["proposals"][0]["change"]["entry"]["files"]
        .as_array()
        .unwrap();
    assert_eq!(check_files.len(), 1);
    assert_eq!(check_files[0]["id"], kept_file_id);
    super::reject(server, owner, check_req["key"].as_str().unwrap()).await;
}

async fn approve_all_single(server: &Server, owner: &Value, req: &Value) {
    read(server, owner, req["key"].as_str().unwrap()).await;
    let response = request(
        server,
        owner,
        Method::POST,
        &approve_proposal_path(req["proposals"][0]["id"].as_str().unwrap()),
        json!({"all": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let approved = response.json::<Value>().await.unwrap();
    assert_eq!(approved["outcome"], "done");
}

async fn attach_by_contributor(
    server: &Server,
    contributor: &Value,
    entry_key: &str,
    version: i64,
    name: &str,
) -> Value {
    let response = request(
        server,
        contributor,
        Method::POST,
        &format!("{}/attach", knowledge_by_key(entry_key)),
        json!({"version": version, "name": name, "encoding": "utf-8", "content": name}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

async fn revise_and_refuse_taken_path(server: &Server, owner: &Value, bob: &Value, req: &Value) {
    let req_id = req["id"].as_str().unwrap();
    let req_key = req["key"].as_str().unwrap();
    let prop_id = req["proposals"][0]["id"].as_str().unwrap();
    body(
        request(
            server,
            bob,
            Method::POST,
            &format!(
                "{}/requests/{req_id}/revisions",
                namespace_space_path("team")
            ),
            json!({"proposal_id": prop_id, "path": "Taken"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    read(server, owner, req_key).await;
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &approve_proposal_path(prop_id),
            json!({"all": true}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
}

async fn assert_refused_attach_rollback(
    server: &Server,
    (owner, bob, carol): (&Value, &Value, &Value),
    guide_key: &str,
) {
    let waiting = attach_by_contributor(server, bob, guide_key, 4, "waiting.txt").await;
    let waiting_req = &waiting["requests"][0];
    let waiting_file_key = waiting["file"]["key"].as_str().unwrap();
    revise_and_refuse_taken_path(server, owner, bob, waiting_req).await;
    assert_problem(
        request(
            server,
            carol,
            Method::GET,
            &format!("{}/files/{waiting_file_key}", namespace_space_path("team")),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    super::reject(server, owner, waiting_req["key"].as_str().unwrap()).await;
}

async fn assert_refused_remove_rollback(
    server: &Server,
    (owner, bob, carol): (&Value, &Value, &Value),
    guide_key: &str,
    (second_file_id, second_file_key): (&str, &str),
) {
    let failing_remove = body(
        request(
            server,
            bob,
            Method::PATCH,
            &knowledge_by_key(guide_key),
            json!({"version": 4, "files": []}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    revise_and_refuse_taken_path(server, owner, bob, &failing_remove).await;
    let still_present = read_knowledge(server, owner, &knowledge_by_key(guide_key)).await;
    assert_eq!(still_present["files"].as_array().unwrap().len(), 1);
    assert_eq!(still_present["files"][0]["id"], second_file_id);
    let file_res = request(
        server,
        carol,
        Method::GET,
        &format!("{}/files/{second_file_key}", namespace_space_path("team")),
        Value::Null,
    )
    .await;
    assert_eq!(file_res.status(), StatusCode::OK);
    super::reject(server, owner, failing_remove["key"].as_str().unwrap()).await;
}

async fn decline_by_agent(server: &Server, agent: &Value, proposal: &Value, quote: &str) {
    call(
        server,
        agent,
        "decline_knowledge",
        json!({
            "space_id": server.space_id(),
            "proposal_id": proposal["id"],
            "hash": proposal["hash"],
            "quote": quote
        }),
    )
    .await;
}

async fn web_approve_all(server: &Server, web: &Value, proposal_id: &str) -> Value {
    body(
        web_post_with(
            server,
            web,
            &approve_proposal_path(proposal_id),
            ("127.0.0.1", None, None),
            json!({"all": true}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

async fn backdate_request_hold(server: &Server, request_id: &str) {
    let database = server.directory.open_database().await;
    let expired = (Utc::now() - Duration::seconds(15)).fixed_offset();
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(Alias::new("deadline_at"), expired)
                .and_where(
                    Expr::col(Alias::new("request_id")).eq(Uuid::parse_str(request_id).unwrap()),
                )
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

async fn assert_added_request_schema(server: &Server) {
    let response = server
        .client
        .get(format!(
            "http://{}/openapi.json",
            server.internal_listen_address
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let document = response.json::<Value>().await.unwrap();
    for path in [
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view",
    ] {
        let operation = &document["paths"][path]["post"];
        assert!(operation.is_object(), "post {path}");
        for status in [
            "400", "401", "403", "404", "409", "413", "415", "422", "500", "503",
        ] {
            let content = &operation["responses"][status]["content"];
            assert!(
                content["application/problem+json"].is_object(),
                "post {path} {status}"
            );
            assert!(
                content.get("application/json").is_none(),
                "post {path} {status} json"
            );
        }
    }
    let schemas = &document["components"]["schemas"];
    for (schema, field) in [
        ("KnowledgeProposalResponse", "viewed"),
        ("RemoveMemberRequest", "requests"),
    ] {
        assert!(
            schemas[schema]["properties"][field].is_object(),
            "{schema}.{field}"
        );
    }
    assert_approve_all_schema(schemas);
}

fn assert_approve_all_schema(schemas: &Value) {
    let decision_req = &schemas["KnowledgeProposalDecisionRequest"];
    assert!(decision_req["properties"]["all"].is_object());
    assert!(
        !required_schema_fields(schemas, "KnowledgeProposalDecisionRequest")
            .contains(&"hash".to_owned())
    );
    for (schema, fields) in [
        (
            "ApproveKnowledgeBatchResponse",
            &["outcome", "approved", "left_out", "request"][..],
        ),
        (
            "ApproveKnowledgeLeftOutResponse",
            &["proposal_id", "code", "message"][..],
        ),
    ] {
        let required = required_schema_fields(schemas, schema);
        for field in fields {
            assert!(required.contains(&(*field).to_owned()), "{schema}.{field}");
        }
    }
}

fn required_schema_fields(schemas: &Value, schema: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let entry = &schemas[schema];
    assert!(entry.is_object(), "Missing schema: {schema}");
    if let Some(required) = entry["required"].as_array() {
        fields.extend(
            required
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned)),
        );
    }
    if let Some(all_of) = entry["allOf"].as_array() {
        for part in all_of {
            if let Some(required) = part["required"].as_array() {
                fields.extend(
                    required
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned)),
                );
            }
            if let Some(reference) = part["$ref"].as_str()
                && let Some(target) = reference.strip_prefix("#/components/schemas/")
            {
                fields.extend(required_schema_fields(schemas, target));
            }
        }
    }
    fields
}

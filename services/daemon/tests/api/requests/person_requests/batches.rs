use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, TEST_PASSWORD, assert_problem, authorize_for, create_space, list_page, login,
    namespace_space_path, request,
};
use crate::idempotency;
use crate::knowledge::helpers::{by_key as knowledge_by_key, seed};
use crate::tasks::helpers::space_member;

use super::helpers::{
    body, by_key, change_entry, knowledge_path, read, setup, submit, submit_path,
};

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
}

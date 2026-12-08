use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, knowledge_key, list_page, login,
    millis, request, request_key, with_millis,
};
use crate::tasks::helpers::{create as create_task, space_member};

use super::helpers::*;

#[tokio::test]
async fn revise_request_keeps_key_and_records_person_and_each_agent() {
    let (server, person) = setup().await;
    let author = authorize_for(&server, &person, "Submitting agent").await;
    let peer = authorize_for(&server, &person, "Revising agent").await;
    let task = create_task(&server, &author, "team", "Review guide").await;
    let first = call(&server, &author, "create_request", json!({
        "task_id":task["task_id"],"action":"create","name":"Guide","summary":"Summary","content":"Original"
    })).await;
    assert_eq!(first["revision"], 1);
    assert!(first.get("was_outdated").is_none());
    assert_eq!(first["reviser_agent_name"], Value::Null);
    let second = revise(
        &server,
        &person,
        &request_key(1),
        json!({"summary":"Person revision"}),
    )
    .await;
    assert_eq!(second["revision"], 2);
    assert_eq!(second["was_outdated"], false);
    assert_eq!(second["outdated"], false);
    assert_eq!(second["revised_by"], "alice");
    assert_eq!(second["reviser_agent_name"], Value::Null);
    assert!(millis(&second["revised_at"]).as_i64().unwrap() > 0);
    let third = call(
        &server,
        &peer,
        "revise_request",
        json!({
            "space":"team","key":request_key(1),"name":"Revised guide","content":"Agent revision"
        }),
    )
    .await;
    assert_eq!(third["key"], first["key"]);
    assert_eq!(third["revision"], 3);
    assert_eq!(third["requester_agent_name"], "Submitting agent");
    assert_eq!(third["reviser_agent_name"], "Revising agent");
    assert_eq!(third["new_summary"], "Person revision");
    let web_record = read(&server, &person, &request_key(1)).await;
    assert_mcp_revision_record(&web_record, &third, false);
    assert_list_attribution(&server, &peer, &third).await;
    refuse_other_decisions(&server, &person, &web_record).await;
    let approved = approve_revision(&server, &person, &request_key(1), 3).await;
    assert_eq!(approved["status"], "approved");
    assert_eq!(
        entry(&server, &person, &knowledge_key(1)).await["content"],
        "Agent revision"
    );
    assert_eq!(
        call_error(
            &server,
            &peer,
            "revise_request",
            json!({"space":"team","key":request_key(1)})
        )
        .await["code"],
        "person_request.decided"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_refuses_changed_content_summary_and_name_until_revised() {
    let (server, person) = setup().await;
    let agent = authorize_for(&server, &person, "Reconciler").await;
    seed(&server, &person, "Guide").await;
    for (index, changes) in [
        json!({"content":"Concurrent content"}),
        json!({"summary":"Concurrent summary"}),
        json!({"name":"Renamed guide"}),
    ]
    .into_iter()
    .enumerate()
    {
        let key = request_key(index + 1);
        let initial = submit(
            &server,
            &person,
            json!({"action":"change","target_key":knowledge_key(1),"content":"Proposed"}),
        )
        .await;
        let current = change_entry(&server, &person, &knowledge_key(1), changes).await;
        let outdated = read(&server, &person, &key).await;
        assert_eq!(outdated["outdated"], true);
        let listed = call(
            &server,
            &agent,
            "list_requests",
            json!({"space":"team","status":"pending"}),
        )
        .await;
        assert_eq!(listed["data"][0]["outdated"], true);
        refuse_outdated(&server, &person, &key).await;
        assert_eq!(entry(&server, &person, &knowledge_key(1)).await, current);
        assert_eq!(read(&server, &person, &key).await, outdated);
        let revised = call(
            &server,
            &agent,
            "revise_request",
            json!({"space":"team","key":key,"content":"Reconciled"}),
        )
        .await;
        assert_eq!(revised["revision"], 2);
        assert_eq!(revised["base_version"], current["version"]);
        assert_eq!(revised["base_name"], current["name"]);
        assert_eq!(revised["outdated"], false);
        assert_eq!(revised["was_outdated"], true);
        assert_eq!(revised["key"], initial["key"]);
        let approved = approve_revision(&server, &person, &key, 2).await;
        assert_eq!(approved["status"], "approved");
        assert_eq!(
            entry(&server, &person, &knowledge_key(1)).await["content"],
            "Reconciled"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn approve_create_refuses_taken_name_and_revise_delete_refreshes_snapshot() {
    let first = request_key(1);
    let second = request_key(2);
    let key = knowledge_key(1);
    let (server, person) = setup().await;
    submit(&server, &person, creation("Guide")).await;
    let original = seed(&server, &person, "GUIDE").await;
    assert_problem(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{}/approve", proposal_path(&first)),
            json!({"revision":1}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    assert_eq!(entry(&server, &person, &key).await, original);
    let unchanged = revise(&server, &person, &first, json!({})).await;
    assert_eq!(unchanged["was_outdated"], true);
    assert_eq!(unchanged["outdated"], true);
    let renamed = revise(&server, &person, &first, json!({"name":"Available"})).await;
    assert_eq!(renamed["was_outdated"], true);
    assert_eq!(renamed["outdated"], false);
    approve_revision(&server, &person, &first, 3).await;
    submit(
        &server,
        &person,
        json!({"action":"delete","target_key":knowledge_key(1)}),
    )
    .await;
    change_entry(&server, &person, &key, json!({"summary":"Changed"})).await;
    assert_problem(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{}/approve", proposal_path(&second)),
            json!({"revision":1}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    let refreshed = revise(&server, &person, &second, json!({})).await;
    assert_eq!(refreshed["was_outdated"], true);
    assert_eq!(refreshed["outdated"], false);
    approve_revision(&server, &person, &second, 2).await;
    assert_eq!(entry(&server, &person, &key).await["kind"], "deletion");
    server.stop().await;
}

#[tokio::test]
async fn revise_request_reports_outdated_change_through_web_api() {
    let (server, person) = setup().await;
    seed(&server, &person, "Guide").await;
    submit(
        &server,
        &person,
        json!({"action":"change","target_key":knowledge_key(1),"content":"Proposal"}),
    )
    .await;
    let current = change_entry(
        &server,
        &person,
        &knowledge_key(1),
        json!({"content":"Person's edit"}),
    )
    .await;
    let mut revised = revise(
        &server,
        &person,
        &request_key(1),
        json!({"content":"Reconciled edit"}),
    )
    .await;
    assert_eq!(
        revised.as_object_mut().unwrap().remove("was_outdated"),
        Some(json!(true))
    );
    assert_eq!(revised["outdated"], false);
    assert_eq!(revised["base_version"], current["version"]);
    assert_eq!(read(&server, &person, &request_key(1)).await, revised);
    let refreshed = revise(&server, &person, &request_key(1), json!({})).await;
    assert_eq!(refreshed["was_outdated"], false);
    assert_eq!(refreshed["outdated"], false);
    approve_revision(&server, &person, &request_key(1), 3).await;
    assert_eq!(
        entry(&server, &person, &knowledge_key(1)).await["content"],
        "Reconciled edit"
    );
    server.stop().await;
}

#[tokio::test]
async fn revise_request_reports_taken_create_name_through_mcp() {
    let (server, person) = setup().await;
    let agent = authorize_for(&server, &person, "Reconciler").await;
    submit(&server, &person, creation("Guide")).await;
    let original = seed(&server, &person, "GUIDE").await;
    let unchanged = call(
        &server,
        &agent,
        "revise_request",
        json!({"space":"team","key":request_key(1)}),
    )
    .await;
    assert_eq!(unchanged["was_outdated"], true);
    assert_eq!(unchanged["outdated"], true);
    let renamed = call(
        &server,
        &agent,
        "revise_request",
        json!({
            "space":"team","key":request_key(1),"name":"Available"
        }),
    )
    .await;
    assert_eq!(renamed["outdated"], false);
    let web_record = read(&server, &person, &request_key(1)).await;
    assert_mcp_revision_record(&web_record, &renamed, true);
    assert_eq!(entry(&server, &person, &knowledge_key(1)).await, original);
    approve_revision(&server, &person, &request_key(1), 3).await;
    assert_eq!(
        entry(&server, &person, &knowledge_key(2)).await["name"],
        "Available"
    );
    server.stop().await;
}

#[tokio::test]
async fn direct_knowledge_writes_refuse_old_version_and_apply_nothing() {
    let (server, person) = setup().await;
    seed(&server, &person, "Guide").await;
    let current = change_entry(
        &server,
        &person,
        &knowledge_key(1),
        json!({"content":"Current"}),
    )
    .await;
    let path = format!("{}/by-key/{}", knowledge_path(), knowledge_key(1));
    for (method, suffix, body) in [
        (
            Method::PATCH,
            "",
            json!({"version":1,"name":"Must not apply","content":"Lost"}),
        ),
        (Method::DELETE, "?version=1", Value::Null),
        (
            Method::POST,
            "/rollback",
            json!({"version":1,"replaced_version":1}),
        ),
    ] {
        assert_problem(
            request(&server, &person, method, &format!("{path}{suffix}"), body).await,
            StatusCode::CONFLICT,
            "knowledge.version_changed",
        )
        .await;
        assert_eq!(entry(&server, &person, &knowledge_key(1)).await, current);
        assert_eq!(
            versions(&server, &person, &knowledge_key(1))
                .await
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    refuse_missing_versions(&server, &person, &path).await;
    let restored = data(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{path}/rollback"),
            json!({"version":1,"replaced_version":2}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(restored["version"], 3);
    assert_eq!(restored["content"], "Content");
    server.stop().await;
}

async fn refuse_other_decisions(server: &Server, person: &Value, third: &Value) {
    for action in ["approve", "decline"] {
        assert_problem(
            request(
                server,
                person,
                Method::POST,
                &format!("{}/{action}", proposal_path(&request_key(1))),
                if action == "approve" {
                    json!({"revision":2})
                } else {
                    json!({"revision":2,"reason":"Old decision"})
                },
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.proposal_changed",
        )
        .await;
    }
    assert_eq!(read(server, person, &request_key(1)).await, *third);
    assert_eq!(
        list_page(server, person, &knowledge_path(), &[]).await["data"],
        json!([])
    );
    space_member(server, person, Method::POST, "contributor").await;
    let bob = login(server, "bob").await;
    let other = authorize_for(server, &bob, "Other party").await;
    assert_problem(
        request(
            server,
            &bob,
            Method::POST,
            &format!("{}/revisions", by_key(&request_key(1))),
            json!({"content":"Forbidden"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        call_error(
            server,
            &other,
            "revise_request",
            json!({"space":"team","key":request_key(1),"content":"Forbidden"})
        )
        .await["code"],
        "space.permission_required"
    );
}

async fn refuse_missing_versions(server: &Server, person: &Value, path: &str) {
    for (method, suffix, body) in [
        (Method::PATCH, "", json!({"content":"Missing version"})),
        (Method::DELETE, "", Value::Null),
        (Method::POST, "/rollback", json!({"version":1})),
    ] {
        let empty_body = body.is_null();
        assert_problem(
            request(server, person, method, &format!("{path}{suffix}"), body).await,
            StatusCode::BAD_REQUEST,
            if suffix.is_empty() && empty_body {
                "request.invalid_query"
            } else {
                "request.invalid_body"
            },
        )
        .await;
    }
}

fn assert_mcp_revision_record(web_record: &Value, mcp_record: &Value, was_outdated: bool) {
    let mut expected = with_millis(web_record.clone());
    expected["space_key"] = json!("team");
    expected["space_name"] = json!("Team");
    expected["was_outdated"] = json!(was_outdated);
    assert_eq!(&expected, mcp_record);
}

async fn assert_list_attribution(server: &Server, peer: &Value, third: &Value) {
    let listed = call(server, peer, "list_requests", json!({"space":"team"})).await;
    assert!(listed["data"][0].get("was_outdated").is_none());
    for field in [
        "revision",
        "outdated",
        "requester_agent_name",
        "reviser_agent_name",
        "revised_by",
        "revised_at",
    ] {
        assert_eq!(listed["data"][0][field], third[field]);
    }
}

async fn refuse_outdated(server: &Server, person: &Value, key: &str) {
    assert_problem(
        request(
            server,
            person,
            Method::POST,
            &format!("{}/approve", proposal_path(key)),
            json!({"revision":1}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
}

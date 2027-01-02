use crate::idempotency;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, authorize_for, call_error, create_space, knowledge_key, list_page,
    list_response, login, millis, namespace_space_path, request, request_key,
};
use crate::tasks::helpers::{create as create_task, space_member};

use helpers::*;

mod approval_relays;
mod batches;
mod control_changes;
pub(crate) use control_changes::step_up_approval;
pub(crate) mod erased_questions;
mod hand_offs;
pub(crate) mod helpers;
pub(crate) mod knowledge_proposals;
mod links;
mod openings;
mod people_controls;
mod relays;
mod revisions;
mod step_ups;
pub(crate) use step_ups::{create_session_with_link, link_token, web_post_with};
mod waiting;

#[tokio::test]
async fn submit_person_request_records_source_task_when_agent_submits() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let task = create_task(&server, &agent, "team", "Improve guide").await;
    let result = submit(&server, &agent, with_task(json!({"action":"create", "path":"Agent guide", "rationale":"Improve password=secret12\u{200b}", "name":format!("sk-{}", "1234567890abcdefghijkl"), "summary":"password=secret12", "content":format!("Bearer {}", "abcdefghijklmnop")}), &task)).await;
    assert_eq!(
        result["proposals"][0]["new_name"],
        "[secret removed by Lorebay]"
    );
    assert_eq!(
        result["proposals"][0]["new_content"],
        "Bearer [secret removed by Lorebay]"
    );
    assert_eq!(
        result["removed"],
        json!([
            "4 secrets removed from R-1's proposal; rotate them.",
            "Hidden text removed from R-1's proposal: 1 zero-width character."
        ])
    );
    assert_eq!(result["task_title"], "Improve guide");
    assert_eq!(result["from_task_key"], task["key"]);
    assert_eq!(
        result["task"],
        json!({"task_id":task["task_id"],"key":task["key"],"short_link":task["short_link"],"state":"working"})
    );
    assert_eq!(result["requester_agent_name"], "Writer");
    assert_eq!(result["requested_by"], "alice");
    let mut expected = result;
    expected.as_object_mut().unwrap().remove("task_title");
    expected.as_object_mut().unwrap().remove("removed");
    expected["interval"] = json!(1);
    assert_eq!(read(&server, &agent, &request_key(1)).await, expected);
    let independent = submit(&server, &agent, json!({"action":"create","path":"Independent","summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
    assert_ne!(independent["id"], expected["id"]);
    assert_eq!(independent["from_task_key"], Value::Null);
    let human = submit(
        &server,
        &owner,
        with_task(creation("Human proposal"), &task),
    )
    .await;
    assert_ne!(human["id"], expected["id"]);
    assert_eq!(human["from_task_key"], task["key"]);
    create_space(&server, &owner, "Other").await;
    let other_path = format!("{}/knowledge/propose", namespace_space_path("other"));
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &other_path,
            batch(with_task(creation("Wrong space"), &task)),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_agent_proposal_contract(&server, &owner, &agent, &task).await;
}

#[tokio::test]
async fn submit_person_request_fails_when_person_is_viewer() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Viewer").await;
    let task = create_task(&server, &agent, "team", "Existing task").await;
    let (_, key) = idempotency::replay(
        &server,
        &bob,
        (Method::POST, "/v1/namespaces/team/spaces"),
        (json!({"name":"Prior key"}), None),
        StatusCode::CREATED,
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (path, body) in [
        (submit_path(), batch(creation("Denied"))),
        (
            format!("{}/R-999/revisions", requests_path()),
            json!({"proposal_id":"01900000-0000-7000-8000-000000000000","summary":"Revised"}),
        ),
    ] {
        let response = idempotency::send(&server, &bob, (Method::POST, &path, &key), body).await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((
            path,
            StatusCode::FORBIDDEN,
            json!("access.role_not_allowed"),
        ));
    }
    assert_eq!(observed, expected);
    for (caller, body) in [
        (&bob, creation("Denied")),
        (&agent, with_task(creation("Denied"), &task)),
    ] {
        assert_problem(
            request(&server, caller, Method::POST, &submit_path(), batch(body)).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
    assert_eq!(
        list_page(&server, &bob, &requests_path(), &[]).await["items"],
        json!([])
    );
    assert_viewer_agent_rationale_refusal(&server, &agent, &task).await;
    submit(&server, &owner, creation("Visible")).await;
    assert_eq!(
        read(&server, &agent, &request_key(1)).await["proposals"][0]["new_content"],
        "Content"
    );
}

#[tokio::test]
async fn submit_person_request_fails_when_task_belongs_to_another_party() {
    let (server, owner) = setup().await;
    let owner_agent = authorize_for(&server, &owner, "Owner writer").await;
    let task = create_task(&server, &owner_agent, "team", "Owner work").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Other writer").await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &submit_path(),
            batch(with_task(creation("Denied"), &task)),
        )
        .await,
        StatusCode::CONFLICT,
        "task.not_holder",
    )
    .await;
    space_member(&server, &owner, Method::DELETE, "contributor").await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &submit_path(),
            batch(with_task(creation("Denied"), &task)),
        )
        .await,
        StatusCode::FORBIDDEN,
        "space.sponsor_removed",
    )
    .await;
    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &submit_path(),
            batch(creation("Denied")),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        request(
            &server,
            &bob,
            Method::GET,
            &by_key(&request_key(1)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn list_person_requests_shows_target_and_proposed_summary() {
    let (server, owner) = setup().await;
    let guide = seed(&server, &owner, "Guide").await;
    submit(&server,&owner,json!({"action":"change","version":1,"target_path":"guide","path":"Renamed","summary":"Proposed summary"})).await;
    let page = list_page(&server, &owner, &requests_path(), &[]).await;
    let row = &page["items"][0];
    assert_eq!(
        row["target"],
        json!({"kind":"entry","id":guide["id"],"key":knowledge_key(1),"short_link":guide["short_link"],"path":"Guide","title":"Guide","version":guide["version"]})
    );
    assert_eq!(row["proposals"][0]["new_path"], "Renamed");
    assert_eq!(row["proposals"][0]["new_summary"], "Proposed summary");
    assert_eq!(row["requested_by"], "alice");
    assert!(row.get("new_content").is_none());
    assert_eq!(
        read(&server, &owner, &request_key(1)).await["proposals"][0]["base_version"],
        1
    );
}

#[tokio::test]
async fn list_person_requests_matches_keyword_in_proposed_name_summary_and_target() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Target needle").await;
    submit(&server, &owner, creation("Name needle")).await;
    let mut body = creation("Other");
    body["summary"] = json!("needle A%_B\\");
    submit(&server, &owner, body).await;
    submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Unrelated"}),
    )
    .await;
    submit(&server, &owner, creation("Unrelated")).await;
    let mut cursor = None;
    let mut keys = Vec::new();
    loop {
        let mut query = vec![("keyword", "NEEDLE"), ("status", "pending"), ("limit", "1")];
        if let Some(cursor) = cursor.as_deref() {
            query.push(("cursor", cursor));
        }
        let page = list_page(&server, &owner, &requests_path(), &query).await;
        keys.push(page["items"][0]["key"].as_str().unwrap().to_owned());
        let Some(next) = page["next_cursor"].as_str() else {
            break;
        };
        cursor = Some(next.to_owned());
        assert!(keys.len() < 4);
    }
    assert_eq!(keys, [request_key(3), request_key(2), request_key(1)]);
    for keyword in ["%", "_", "\\", "a%_b\\"] {
        let page = list_page(&server, &owner, &requests_path(), &[("keyword", keyword)]).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["key"], request_key(2));
    }
    reject(&server, &owner, &request_key(2)).await;
    assert_eq!(
        list_page(
            &server,
            &owner,
            &requests_path(),
            &[("status", "pending"), ("keyword", "a%_b\\")]
        )
        .await["items"],
        json!([])
    );
    for keyword in [
        "Bad\0keyword".to_owned(),
        String::new(),
        " ".to_owned(),
        "a".repeat(201),
    ] {
        assert_problem(
            list_response(&requests_path(), &server, &owner, &[("keyword", &keyword)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

#[tokio::test]
async fn read_person_request_rebases_disjoint_entry_changes() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let init_req =
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Proposed"});
    let initial = submit(&server, &owner, init_req).await;
    change_entry(
        &server,
        &owner,
        &knowledge_key(1),
        json!({"summary":"Changed"}),
    )
    .await;
    let rebased = read(&server, &owner, &request_key(1)).await;
    let prop = &rebased["proposals"][0];
    assert_eq!(
        (&prop["outdated"], &prop["base_version"]),
        (&json!(false), &json!(2))
    );
    assert_ne!(prop["hash"], initial["proposals"][0]["hash"]);
    let path = proposal_path(&server, &request_key(1)).await;
    let stale_body = json!({"hash":initial["proposals"][0]["hash"]});
    let stale = request(
        &server,
        &owner,
        Method::POST,
        &format!("{path}/approve"),
        stale_body,
    )
    .await;
    let problem = assert_problem(stale, StatusCode::CONFLICT, "knowledge.proposal_changed").await;
    assert!(problem["proposal"]["difference"].is_array());
    let mut returned = problem["proposal"].clone();
    returned.as_object_mut().unwrap().remove("difference");
    assert_eq!(&returned, prop);
    let approve = request(
        &server,
        &owner,
        Method::POST,
        &format!("{path}/approve"),
        json!({"hash":prop["hash"]}),
    )
    .await;
    body(approve, StatusCode::OK).await;
    let result = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(
        (&result["summary"], &result["content"]),
        (&json!("Changed"), &json!("Proposed"))
    );
    server.stop().await;
}

#[tokio::test]
async fn decline_person_request_refuses_stale_hash_with_rebased_diff() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let initial = submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Proposed"}),
    )
    .await;
    change_entry(
        &server,
        &owner,
        &knowledge_key(1),
        json!({"summary":"Changed"}),
    )
    .await;
    let rebased = read(&server, &owner, &request_key(1)).await;
    let path = proposal_path(&server, &request_key(1)).await;
    let problem = assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{path}/decline"),
            json!({"hash":initial["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    assert!(problem["proposal"]["difference"].is_array());
    assert_eq!(read(&server, &owner, &request_key(1)).await, rebased);
    server.stop().await;
}

#[tokio::test]
async fn reject_person_request_keeps_person_request_with_reason() {
    let (server, owner) = setup().await;
    submit(&server, &owner, creation("Guide")).await;
    let mut rejected = body(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{}/decline", proposal_path(&server, &request_key(1)).await),
            json!({"hash":read(&server, &owner, &request_key(1)).await["proposals"][0]["hash"],"text":"password=secret12"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        rejected.as_object_mut().unwrap().remove("removed"),
        Some(json!([
            "1 secret removed from R-1's decline reason; rotate it."
        ]))
    );
    assert_eq!(rejected["proposals"][0]["status"], "rejected");
    assert_eq!(rejected["proposals"][0]["new_content"], "Content");
    assert_eq!(
        rejected["proposals"][0]["reject_reason"],
        "password=[secret removed by Lorebay]"
    );
    assert_eq!(rejected["requested_by"], "alice");
    assert_eq!(rejected["decided_by"], "alice");
    assert!(millis(&rejected["decided_at"]).as_i64().unwrap() > 0);
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    let mut read_back = rejected.clone();
    read_back["proposals"][0]["viewed"] = json!(false);
    assert_eq!(read(&server, &bob, &request_key(1)).await, read_back);
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
}

#[tokio::test]
async fn withdraw_request_withdraws_own_request_once() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let person = submit(&server, &bob, creation("Person guide")).await;
    let hidden_id = person["id"].as_str().unwrap().to_owned();
    let agent = authorize_for(&server, &bob, "Writer").await;
    let task = create_task(&server, &agent, "team", "Work").await;
    let asked = submit_from_task(&server, &agent, &task).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &format!(
                "{}/withdraw",
                by_key("00000000-0000-7000-8000-000000000001")
            ),
            json!({}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for (caller, parent) in [(&bob, person), (&agent, asked)] {
        assert_whole_withdrawal(&server, &owner, caller, &parent).await;
    }
    space_member(&server, &owner, Method::DELETE, "contributor").await;
    assert_problem(
        request(
            &server,
            &bob,
            Method::POST,
            &format!("/v1/namespaces/team/requests/{hidden_id}/withdraw"),
            json!({}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
}

async fn assert_whole_withdrawal(server: &Server, owner: &Value, caller: &Value, parent: &Value) {
    let key = parent["key"].as_str().unwrap();
    let path = format!("{}/withdraw", by_key(key));
    assert_problem(
        request(server, owner, Method::POST, &path, json!({})).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let invalid = json!({"proposal":"invalid"});
    assert_problem(
        request(server, caller, Method::POST, &path, invalid).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let (first, _) = idempotency::replay(
        server,
        caller,
        (Method::POST, &path),
        (
            json!({}),
            Some(json!({"proposal": parent["proposals"][0]["id"]})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(first["outcome"], "done");
    assert_eq!(first["status"], "withdrawn");
    assert_eq!(first["proposals"][0]["status"], "withdrawn");
    let id = first["id"].as_str().unwrap();
    let path = format!("/v1/namespaces/team/requests/{id}/withdraw");
    let (namespace, _) = idempotency::replay(
        server,
        caller,
        (Method::POST, &path),
        (json!({}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(namespace, first);
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &format!("{}/approve", proposal_path(server, key).await),
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.already_withdrawn",
    )
    .await;
}

#[tokio::test]
async fn approve_person_request_refuses_stale_proposal_after_entry_removal() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let initial = submit(&server, &owner,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Restored content"})).await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let agent_proposal = submit(&server, &agent,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Agent edit","rationale":"Improve the guide"})).await;
    delete_entry(&server, &owner, &knowledge_key(1)).await;
    let stale = read(&server, &owner, &request_key(1)).await;
    assert_eq!(stale["proposals"][0]["status"], "stale");
    assert_eq!(stale["status"], "stale");
    assert_stale_proposal_refusals(&server, (&owner, &agent), &initial, &agent_proposal, &stale)
        .await;
    let replacement = submit(&server, &owner, json!({"action":"change","version":2,"target_key":knowledge_key(1),"content":"Restored content"})).await;
    approve(&server, &owner, replacement["key"].as_str().unwrap()).await;
    assert_eq!(
        entry(&server, &owner, &knowledge_key(1)).await["content"],
        "Restored content"
    );
    let after_restore = read(&server, &owner, &request_key(1)).await;
    assert_eq!(after_restore["status"], "stale");
    assert_eq!(after_restore["proposals"][0]["status"], "stale");
}

async fn assert_stale_proposal_refusals(
    server: &Server,
    (owner, agent): (&Value, &Value),
    initial: &Value,
    agent_proposal: &Value,
    stale: &Value,
) {
    for action in ["approve", "decline"] {
        assert_problem(
            request(
                server,
                owner,
                Method::POST,
                &format!("{}/{action}", proposal_path(server, &request_key(1)).await),
                json!({"hash":initial["proposals"][0]["hash"]}),
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.proposal_stale",
        )
        .await;
    }
    assert_problem(
        request(
            server,
            owner,
            Method::POST,
            &format!("{}/revisions", by_key(&request_key(1))),
            json!({"proposal_id":initial["proposals"][0]["id"]}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_stale",
    )
    .await;
    assert_eq!(read(server, owner, &request_key(1)).await, *stale);
    assert_eq!(
        call_error(
            server,
            agent,
            "revise_request",
            json!({
                "request_id":agent_proposal["id"],
                "proposal_id":agent_proposal["proposals"][0]["id"],
                "content":"Revised"
            }),
        )
        .await["code"],
        "knowledge.proposal_stale"
    );
}

#[tokio::test]
async fn approve_person_request_renames_entry_with_version() {
    let (server, owner) = setup().await;
    let original = seed(&server, &owner, "Guide").await;
    submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_path":"Guide","path":"docs/Guide"}),
    )
    .await;
    approve(&server, &owner, &request_key(1)).await;
    let renamed = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(renamed["path"], "docs/Guide");
    assert_eq!(renamed["version"], 2);
    for field in ["key", "content", "summary"] {
        assert_eq!(renamed[field], original[field]);
    }
    assert_eq!(renamed["provenance"]["approved_by"]["name"], "alice");
    let history = versions(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_version(&history[0], 2, "content", "alice", Some(&request_key(1)));
    assert_version(&history[1], 1, "content", "alice", None);
}

#[tokio::test]
async fn approve_person_request_deletes_entry_when_action_is_delete() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let before = versions(&server, &owner, &knowledge_key(1)).await;
    submit(
        &server,
        &owner,
        json!({"action":"delete","version":1,"target_key":knowledge_key(1)}),
    )
    .await;
    approve(&server, &owner, &request_key(1)).await;
    let deleted = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(deleted["kind"], "deletion");
    assert_eq!(deleted["content"], Value::Null);
    assert_eq!(deleted["summary"], Value::Null);
    let history = versions(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_version(&history[0], 2, "deletion", "alice", Some(&request_key(1)));
    assert_eq!(history[1], before[0]);
    assert_eq!(
        prior_entry(&server, &owner, &knowledge_key(1), 1).await["content"],
        "Content"
    );
    let agent = authorize_for(&server, &owner, "Reader").await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::GET,
            &format!("{}/{}", knowledge_path(), knowledge_key(1)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(versions(&server, &owner, &knowledge_key(1)).await, history);
    assert_eq!(entry(&server, &owner, &knowledge_key(1)).await, deleted);
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
}

mod actions;
pub(crate) mod arrivals;
async fn assert_proposal_rationale_refusals(server: &Server, owner: &Value, agent: &Value) {
    for value in [
        None,
        Some(json!(" ")),
        Some(json!("\u{200b}")),
        Some(json!("two\nlines")),
        Some(json!("two\rlines")),
        Some(json!("bad\0text")),
        Some(json!("\u{754c}".repeat(201))),
    ] {
        let mut proposal = creation("No rationale");
        if let Some(value) = value {
            proposal["rationale"] = value;
        }
        for keyed in [false, true] {
            let response = if keyed {
                idempotency::send(
                    server,
                    agent,
                    (
                        Method::POST,
                        &submit_path(),
                        &uuid::Uuid::now_v7().to_string(),
                    ),
                    batch(proposal.clone()),
                )
                .await
            } else {
                request(
                    server,
                    agent,
                    Method::POST,
                    &submit_path(),
                    batch(proposal.clone()),
                )
                .await
            };
            let problem = assert_problem(
                response,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await;
            assert_eq!(problem["errors"][0]["field"], "rationale");
        }
    }
    assert_person_rationale_and_batch(server, owner, agent).await;
}

async fn assert_proposal_versions(server: &Server, owner: &Value, agent: &Value) {
    let target = seed(server, owner, "Versioned guide").await;
    let key = target["key"].as_str().unwrap();
    let current = change_entry(server, owner, key, json!({"summary":"Current summary"})).await;
    assert_eq!(current["version"], 2);
    for action in ["change", "delete"] {
        let mut proposal =
            json!({"action":action,"target_key":key,"version":1,"rationale":"Update the guide"});
        if action == "change" {
            proposal["content"] = json!("Proposed body");
        }
        let token = uuid::Uuid::now_v7().to_string();
        let before = list_page(server, owner, &requests_path(), &[]).await;
        let response = idempotency::send(
            server,
            agent,
            (Method::POST, &submit_path(), &token),
            batch(proposal.clone()),
        )
        .await;
        let problem =
            assert_problem(response, StatusCode::CONFLICT, "knowledge.version_changed").await;
        assert_eq!(
            list_page(server, owner, &requests_path(), &[]).await,
            before
        );
        assert!(problem["detail"].as_str().unwrap().contains("version 2"));
        proposal["version"] = json!(2);
        let accepted = body(
            idempotency::send(
                server,
                agent,
                (Method::POST, &submit_path(), &token),
                batch(proposal),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(accepted["proposals"][0]["base_version"], 2);
    }
    assert_agent_rationale_replay(server, agent, key).await;
    assert_person_proposal_versions(server, owner, key).await;
}

async fn assert_agent_proposal_contract(
    server: &Server,
    owner: &Value,
    agent: &Value,
    task: &Value,
) {
    assert_eq!(
        read(server, agent, &request_key(1)).await["proposals"][0]["rationale"],
        "Improve password=[secret removed by Lorebay]"
    );
    submit_deleted_targets(server, owner, agent, task).await;
    assert_proposal_rationale_refusals(server, owner, agent).await;
    assert_proposal_versions(server, owner, agent).await;
}

async fn assert_viewer_agent_rationale_refusal(server: &Server, agent: &Value, task: &Value) {
    assert_problem(
        idempotency::send(
            server,
            agent,
            (
                Method::POST,
                &submit_path(),
                &uuid::Uuid::now_v7().to_string(),
            ),
            batch(with_task(creation("Denied"), task)),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
}

async fn assert_person_rationale_and_batch(server: &Server, owner: &Value, agent: &Value) {
    let mut personal = creation("Person rationale");
    personal["rationale"] = json!("A reason");
    let problem = assert_problem(
        request(server, owner, Method::POST, &submit_path(), batch(personal)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "rationale");
    let invalid_batch = json!({"proposals":[{"action":"delete","target_key":"K-999","version":1,"rationale":"Remove missing guide"},{"action":"create","path":"Later","summary":"Summary","content":"Body"}]});
    let problem = assert_problem(
        request(server, agent, Method::POST, &submit_path(), invalid_batch).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "rationale");
}

async fn assert_person_proposal_versions(server: &Server, owner: &Value, key: &str) {
    let before = list_page(server, owner, &requests_path(), &[]).await;
    let stale = json!({"action":"change","target_key":key,"version":1,"content":"Older proposal"});
    for proposals in [
        json!([stale]),
        json!([{"action":"change","target_key":key,"version":3,"content":"Future"}]),
        json!([{"action":"delete","target_key":key,"version":1}]),
        json!([{"action":"delete","target_key":key,"version":3}]),
        json!([creation("Rolled back"), stale]),
    ] {
        let body = json!({"proposals":proposals});
        let problem = assert_problem(
            request(server, owner, Method::POST, &submit_path(), body).await,
            StatusCode::CONFLICT,
            "knowledge.version_changed",
        )
        .await;
        assert!(problem["detail"].as_str().unwrap().contains("version 2"));
    }
    assert_eq!(
        list_page(server, owner, &requests_path(), &[]).await,
        before
    );
    for proposal in [
        json!({"action":"delete","target_key":key}),
        json!({"action":"change","target_key":key,"content":"Missing version"}),
        json!({"action":"create","path":"Version on create","version":1,"summary":"Summary","content":"Body"}),
    ] {
        let problem = assert_problem(
            request(server, owner, Method::POST, &submit_path(), batch(proposal)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "version");
    }
}

async fn assert_agent_rationale_replay(server: &Server, agent: &Value, key: &str) {
    let proposal = json!({"action":"change","target_key":key,"version":2,"content":"Proposed body","rationale":"Improve password=secret12"});
    let (first, _) = idempotency::replay(
        server,
        agent,
        (Method::POST, &submit_path()),
        (batch(proposal), None),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        first["requests"][0]["proposals"][0]["rationale"],
        "Improve password=[secret removed by Lorebay]"
    );
    assert_eq!(first["requests"][0]["proposals"][0]["base_version"], 2);
    assert!(first["requests"][0].get("removed").is_some());
}

async fn decline_code(server: &Server, caller: &Value, proposal: &Value, input: Value) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!(
                "{}/proposals/{}/decline",
                knowledge_path(),
                proposal["id"].as_str().unwrap()
            ),
            input,
        )
        .await,
        StatusCode::OK,
    )
    .await
}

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
mod hand_offs;
pub(crate) mod helpers;
pub(crate) mod knowledge_proposals;
mod links;
mod openings;
mod people_controls;
mod relays;
mod revisions;
mod step_ups;
pub(crate) use step_ups::web_post_with;
mod waiting;

#[tokio::test]
async fn submit_person_request_returns_pending_person_request_with_key() {
    let (server, owner) = setup().await;
    let person_request = submit(&server, &owner, creation("Guide")).await;
    assert_eq!(
        person_request["proposals"][0].get("rationale"),
        Some(&Value::Null)
    );
    assert_eq!(person_request["kind"], "proposal");
    assert_eq!(person_request["verb"], "review");
    assert_eq!(person_request["blocking"], false);
    assert_eq!(person_request.get("agent_open_count"), Some(&Value::Null));
    assert_eq!(person_request["key"], request_key(1));
    assert_eq!(person_request["proposals"][0]["action"], "create");
    assert_eq!(person_request["status"], "pending");
    assert_eq!(
        person_request["proposals"][0]["hash"]
            .as_str()
            .map(str::len),
        Some(64)
    );
    assert_eq!(person_request["requested_by"], "alice");
    assert_eq!(person_request["proposals"][0]["new_path"], "Guide");
    assert_eq!(person_request["proposals"][0]["new_summary"], "Summary");
    assert_eq!(person_request["proposals"][0]["new_content"], "Content");
    assert_eq!(person_request["from_task_key"], Value::Null);
    assert_eq!(person_request["proposals"][0]["outdated"], false);
    assert_eq!(person_request["target"]["key"], knowledge_key(1));
    assert_eq!(person_request["waits_on"]["name"], "alice");
    assert_eq!(
        person_request["proposals"][0]["hash"],
        lorebay_types::sha256_hex(
            r#"{"body":"Content","name":"Guide","name_explicit":false,"path":"Guide","rule":false,"summary":"Summary"}"#
        )
    );
    assert_eq!(
        person_request["proposals"][0]["decisions"][0]["bound"],
        json!({"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]})
    );
    let mut expected = person_request.clone();
    expected["proposals"][0]["viewed"] = json!(true);
    assert_eq!(read(&server, &owner, &request_key(1)).await, expected);
    assert_eq!(
        submit(&server, &owner, creation("Next")).await["key"],
        request_key(2)
    );
    for target in [
        json!({"action":"delete","version":1,"target_path":"Missing"}),
        json!({"action":"delete","version":1,"target_key":knowledge_key(99)}),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, &submit_path(), batch(target)).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
    assert_keyed_request_writes(&server, &owner).await;
}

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
#[expect(
    clippy::too_many_lines,
    reason = "Keeps both refusals and the unclaimed-key approval in one scenario."
)]
async fn read_person_request_rebases_disjoint_entry_changes() {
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
    assert_eq!(rebased["proposals"][0]["outdated"], false);
    assert_eq!(rebased["proposals"][0]["base_version"], 2);
    assert_ne!(
        rebased["proposals"][0]["hash"],
        initial["proposals"][0]["hash"]
    );
    let key = uuid::Uuid::now_v7().to_string();
    for action in ["approve", "decline"] {
        let problem = assert_problem(
            idempotency::send(
                &server,
                &owner,
                (
                    Method::POST,
                    &format!("{}/{action}", proposal_path(&server, &request_key(1)).await),
                    &key,
                ),
                json!({"hash":initial["proposals"][0]["hash"]}),
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.proposal_changed",
        )
        .await;
        assert!(problem["proposal"]["difference"].is_array());
        let mut returned = problem["proposal"].clone();
        returned.as_object_mut().unwrap().remove("difference");
        assert_eq!(returned, rebased["proposals"][0]);
        assert_eq!(read(&server, &owner, &request_key(1)).await, rebased);
    }
    body(
        idempotency::send(
            &server,
            &owner,
            (
                Method::POST,
                &format!("{}/approve", proposal_path(&server, &request_key(1)).await),
                &key,
            ),
            json!({"hash":rebased["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let result = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(result["summary"], "Changed");
    assert_eq!(result["content"], "Proposed");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn approve_person_request_creates_entry_that_agents_can_read() {
    let (server, owner) = setup().await;
    for action in ["approve", "decline"] {
        let path = format!(
            "{}/knowledge/proposals/not-a-uuid/{action}",
            namespace_space_path("team")
        );
        assert_problem(
            idempotency::send(
                &server,
                &owner,
                (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
                if action == "approve" {
                    json!({"hash":"unread"})
                } else {
                    json!({"text":"Invalid proposal", "hash":"unread"})
                },
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Reader").await;
    let mut observed = Vec::new();
    for action in ["approve", "decline"] {
        let path = format!(
            "{}/knowledge/proposals/not-a-uuid/{action}",
            namespace_space_path("team")
        );
        let response = idempotency::send(
            &server,
            &agent,
            (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
            if action == "approve" {
                json!({"hash":"unread"})
            } else {
                json!({"hash":"unread","text":"Declined"})
            },
        )
        .await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((action, status, problem["code"].clone()));
    }
    assert_eq!(
        observed,
        [
            ("approve", StatusCode::NOT_FOUND, json!("not_found.generic")),
            ("decline", StatusCode::NOT_FOUND, json!("not_found.generic")),
        ]
    );
    let proposed = submit(&server, &bob, creation("Guide")).await;
    let approved = approve(&server, &owner, proposed["key"].as_str().unwrap()).await;
    assert_eq!(approved["proposals"][0]["status"], "approved");
    assert_eq!(approved["decided_by"], "alice");
    assert!(millis(&approved["decided_at"]).as_i64().unwrap() > 0);
    let guide = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(
        approved["target"],
        json!({"kind":"entry","id":guide["id"],"key":knowledge_key(1),"short_link":guide["short_link"],"path":"Guide","title":"Guide","version":guide["version"]})
    );
    assert_eq!(
        entry(&server, &agent, &knowledge_key(1)).await["content"],
        "Content"
    );
    assert_eq!(approved["applied"]["entry_id"], guide["id"]);
    assert_eq!(approved["applied"]["version"], guide["version"]);
    assert_eq!(approved["applied"]["edited"], false);
    assert!(approved["applied"]["edited_by"].is_null());
    let mut read_back = approved.clone();
    read_back.as_object_mut().unwrap().remove("applied");
    read_back["proposals"][0]["viewed"] = json!(false);
    assert_eq!(read(&server, &bob, &request_key(1)).await, read_back);
}

#[tokio::test]
async fn approve_person_request_fails_when_contributor_approves_own_partys_person_request() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    submit(&server, &bob, creation("Person guide")).await;
    let agent = authorize_for(&server, &bob, "Writer").await;
    let task = create_task(&server, &agent, "team", "Work").await;
    submit_from_task(&server, &agent, &task).await;
    for (key, detail) in [
        (
            request_key(1),
            "You proposed this, so an owner or admin approves it",
        ),
        (
            request_key(2),
            "Your agent proposed this, so an owner or admin approves it",
        ),
    ] {
        let problem = assert_problem(
            request(
                &server,
                &bob,
                Method::POST,
                &format!("{}/approve", proposal_path(&server, &key).await),
                json!({"hash":"unread"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_eq!(problem["detail"], detail);
        assert_eq!(read(&server, &bob, &key).await["status"], "pending");
    }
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
    let second = submit(
        &server,
        &owner,
        json!({"action":"delete","version":2,"target_path":"guide"}),
    )
    .await;
    assert_eq!(second["proposals"][0]["base_version"], 2);
    assert_eq!(
        approve(&server, &owner, &request_key(2)).await["proposals"][0]["status"],
        "approved"
    );
    assert_eq!(versions(&server, &owner, &knowledge_key(1)).await, history);
    assert_eq!(entry(&server, &owner, &knowledge_key(1)).await, deleted);
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_keyed_request_writes(server: &Server, owner: &Value) {
    let proposals = json!({"proposals":[creation("Keyed proposal"), creation("Keyed second")]});
    let (batch, _) = idempotency::replay(
        server,
        owner,
        (Method::POST, &submit_path()),
        (proposals, Some(json!({"proposals":[creation("Changed")]}))),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(batch["requests"].as_array().unwrap().len(), 2);
    let first = &batch["requests"][0];
    let proposal = first["proposal_ids"][0].as_str().unwrap();
    let revisions = format!(
        "{}/{}/revisions",
        requests_path(),
        first["id"].as_str().unwrap()
    );
    idempotency::replay(
        server,
        owner,
        (Method::POST, &revisions),
        (
            json!({"proposal_id":proposal,"summary":"Revised"}),
            Some(json!({"proposal_id":proposal,"summary":"Revised","name":null})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let path = format!(
        "{}/knowledge/proposals/{proposal}/approve",
        namespace_space_path("team")
    );
    idempotency::replay(
        server,
        owner,
        (Method::POST, &path),
        (json!({"hash":read(server, owner, first["id"].as_str().unwrap()).await["proposals"][0]["hash"]}), Some(json!({"hash":"different"}))),
        StatusCode::OK,
    )
    .await;
    let second = batch["requests"][1]["proposal_ids"][0].as_str().unwrap();
    let path = format!(
        "{}/knowledge/proposals/{second}/decline",
        namespace_space_path("team")
    );
    idempotency::replay(
        server,
        owner,
        (Method::POST, &path),
        (
            json!({"hash":batch["requests"][1]["proposals"][0]["hash"],"text":"Declined"}),
            Some(json!({"hash":batch["requests"][1]["proposals"][0]["hash"],"text":"Different"})),
        ),
        StatusCode::OK,
    )
    .await;
    let free = uuid::Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            server,
            owner,
            (Method::POST, &submit_path(), &free),
            json!({"proposals":[{"action":"delete","version":1,"target_key":"K-999"}]}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            owner,
            (Method::POST, &submit_path(), &free),
            json!({"proposals":[creation("After refused proposal")]})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    space_member(server, owner, Method::POST, "contributor").await;
    let bob = login(server, "bob").await;
    let body = json!({"proposals":[creation("Contributor keyed proposal")]});
    let (_, key) = idempotency::replay(
        server,
        &bob,
        (Method::POST, &submit_path()),
        (body.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    space_member(server, owner, Method::PATCH, "viewer").await;
    assert_problem(
        idempotency::send(server, &bob, (Method::POST, &submit_path(), &key), body).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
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

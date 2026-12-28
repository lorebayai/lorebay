use crate::helpers as api_helpers;
use crate::idempotency;
use crate::tasks::helpers as task_helpers;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::knowledge::helpers::{text_refusals, without_health_fields};
use api_helpers::{
    Server, TEST_PASSWORD, assert_invalid_cursor_times, assert_problem, authorize_for, call,
    call_error, create_space, knowledge_key, list_page, list_response, login, millis,
    namespace_space_path, request, request_key, task_key,
};
use task_helpers::{create as create_task, space_member, tasks_path};

use helpers::*;

mod approval_relays;
mod batches;
mod control_changes;
pub(crate) mod helpers;
pub(crate) mod knowledge_proposals;
mod links;
mod openings;
mod relays;
mod revisions;
mod step_ups;
pub(crate) use step_ups::{create_session_with_link, link_token, web_post_with};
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
    assert_eq!(read(&server, &owner, &request_key(1)).await, person_request);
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
async fn submit_person_request_succeeds_when_task_is_done() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let task = create_task(&server, &agent, "team", "Finished work").await;
    body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!(
                "{}/{}/finish",
                tasks_path(),
                task["task_id"].as_str().unwrap()
            ),
            json!({"state":"done","result":{"headline":"Done"}}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        submit_from_task(&server, &agent, &task).await["status"],
        "pending"
    );
    assert_eq!(
        read(&server, &owner, &request_key(1)).await["from_task_key"],
        task_key(1)
    );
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
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
async fn submit_person_request_fails_when_change_carries_no_field() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for (suffix, body) in [
        (
            "/knowledge/propose",
            json!({"proposals":[{"action":"create","path":"", "summary":"Summary","content":"Body"}]}),
        ),
        (
            "/requests/R-999/revisions",
            json!({"proposal_id":"01900000-0000-7000-8000-000000000000","summary":""}),
        ),
    ] {
        let path = format!("{}{suffix}", namespace_space_path("missing"));
        let response = idempotency::send(
            &server,
            &owner,
            (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
            body,
        )
        .await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((
            path,
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("validation.failed"),
        ));
    }
    assert_eq!(observed, expected);
    for body in [
        json!({"action":"change","version":1,"target_key":knowledge_key(1)}),
        json!({"action":"change","version":1,"target_path":"Guide","target_key":knowledge_key(1),"content":"New"}),
        json!({"action":"delete","version":1,"target_path":"Guide","content":"Forbidden"}),
        json!({"action":"create","path":"a/../b","summary":"Summary","content":"Body"}),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, &submit_path(), batch(body)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    for (body, field) in [
        (
            json!({"action":"create","path":"Unused","summary":"Summary\0","content":"Body"}),
            "summary",
        ),
        (
            json!({"action":"create","path":"Unused","summary":"Summary","content":"Body\0"}),
            "content",
        ),
    ] {
        let problem = assert_problem(
            request(&server, &owner, Method::POST, &submit_path(), batch(body)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert_eq!(
            problem["errors"][0]["detail"],
            "Must not contain NUL bytes."
        );
    }
    for body in [
        json!({"action":"create","path":"RuleCreate","summary":"Summary","content":"Body","rule":true}),
        json!({"action":"delete","version":1,"target_key":knowledge_key(1),"rule":true}),
    ] {
        let problem = assert_problem(
            request(&server, &owner, Method::POST, &submit_path(), batch(body)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "rule");
    }
    for body in [
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":null}),
        json!({"action":"change","version":1,"target_path":null,"target_key":null,"path":"Other"}),
    ] {
        assert_problem(
            request(&server, &owner, Method::POST, &submit_path(), batch(body)).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
    assert_eq!(
        list_page(&server, &owner, &requests_path(), &[]).await["items"],
        json!([])
    );
    assert_proposal_text_limits(&server, &owner).await;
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
async fn list_person_requests_returns_only_matching_status() {
    let (server, owner) = setup().await;
    for name in ["First", "Second", "Third", "Fourth"] {
        submit(&server, &owner, creation(name)).await;
    }
    approve(&server, &owner, &request_key(1)).await;
    reject(&server, &owner, &request_key(2)).await;
    let page = list_page(
        &server,
        &owner,
        &requests_path(),
        &[("status", "pending"), ("limit", "1")],
    )
    .await;
    assert_eq!(page["items"][0]["key"], request_key(4));
    let cursor = page["next_cursor"].as_str().unwrap();
    assert_eq!(
        list_page(
            &server,
            &owner,
            &requests_path(),
            &[("status", "pending"), ("cursor", cursor)]
        )
        .await["items"][0]["key"],
        request_key(3)
    );
    for query in [
        vec![("status", "approved"), ("cursor", cursor)],
        vec![
            ("status", "pending"),
            ("keyword", "Third"),
            ("cursor", cursor),
        ],
        vec![("status", "unknown")],
        vec![("limit", "0")],
        vec![("cursor", "invalid")],
    ] {
        assert_problem(
            list_response(&requests_path(), &server, &owner, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    assert_invalid_cursor_times(
        &server,
        &owner,
        &format!("{}?status=pending", requests_path()),
        cursor,
        |time| json!({"created_at":time,"number":1}).to_string(),
    )
    .await;
    assert_resolved_requests(&server, &owner).await;
    let all = list_page(&server, &owner, &requests_path(), &[]).await;
    assert_eq!(all["items"][0]["key"], request_key(4));
    assert_eq!(all["items"][3]["key"], request_key(1));
}

async fn assert_resolved_requests(server: &Server, owner: &Value) {
    let resolved = list_page(server, owner, &requests_path(), &[("status", "resolved")]).await;
    assert_eq!(resolved["items"].as_array().unwrap().len(), 2);
    for (index, key, outcome) in [
        (0, request_key(2), "rejected"),
        (1, request_key(1), "approved"),
    ] {
        assert_eq!(resolved["items"][index]["key"], key);
        assert_eq!(resolved["items"][index]["status"], "resolved");
        assert_eq!(resolved["items"][index]["proposals"][0]["status"], outcome);
    }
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
async fn submit_person_request_accepts_content_at_size_limit() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let task = create_task(&server, &agent, "team", "Large request").await;
    seed(&server, &owner, &"\u{1f680}".repeat(200)).await;
    let task_id = format!(",\"task_id\":\"{}\"", task["task_id"].as_str().unwrap());
    for (caller_index, (caller, source)) in [(&owner, ""), (&agent, task_id.as_str())]
        .into_iter()
        .enumerate()
    {
        for action in ["create", "change"] {
            let target = if action == "change" {
                format!(
                    ",\"version\":1,\"target_path\":\"{}\"",
                    "\\ud83d\\ude80".repeat(200)
                )
            } else {
                String::new()
            };
            let name = if action == "change" {
                "\\ud83d\\ude80"
            } else if caller_index == 0 {
                "\\ud83d\\ude81"
            } else {
                "\\ud83d\\ude82"
            };
            let rationale = rationale_field(caller_index);
            let body = format!(
                "{{\"proposals\":[{{\"action\":\"{action}\"{rationale},\"path\":\"{}\",\"summary\":\"{}\",\"content\":\"{}\"{target}}}]{source}}}",
                name.repeat(200),
                "\\ud83d\\ude80".repeat(120),
                "\\u0061".repeat(50_000)
            );
            assert_proposal_body(&server, &owner, caller, body).await;
        }
    }
    assert_proposal_text_successes(&server, &owner).await;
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
async fn pending_create_reserves_name_until_declined() {
    let (server, owner) = setup().await;
    let proposed = submit(&server, &owner, creation("Guide")).await;
    assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &knowledge_path(),
            json!({"path":"GUIDE","summary":"Summary","content":"Content"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
    assert_eq!(read(&server, &owner, &request_key(1)).await, proposed);
    reject(&server, &owner, &request_key(1)).await;
    let replacement = seed(&server, &owner, "GUIDE").await;
    assert_ne!(replacement["id"], proposed["target"]["id"]);
    assert_eq!(replacement["key"], knowledge_key(2));
    assert_problem(
        request(
            &server,
            &owner,
            Method::GET,
            &format!("{}/{}", knowledge_path(), knowledge_key(1)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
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
async fn approve_person_request_succeeds_when_admin_approves_own_person_request() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    submit(&server, &bob, creation("Admin guide")).await;
    let approved = approve(&server, &bob, &request_key(1)).await;
    assert_eq!(approved["decided_by"], "bob");
    assert_eq!(
        approved["proposals"][0]["approval_mark"],
        "bob's own proposal"
    );
    let current = entry(&server, &bob, &knowledge_key(1)).await;
    assert_eq!(current["provenance"]["approved_by"]["name"], "bob");
    assert_eq!(current["provenance"]["mark"], "bob's own proposal");
    let agent = authorize_for(&server, &bob, "Writer").await;
    let task = create_task(&server, &agent, "team", "Work").await;
    submit_from_task(&server, &agent, &task).await;
    let approved_agent = approve(&server, &bob, &request_key(2)).await;
    assert_eq!(
        approved_agent["proposals"][0]["approval_mark"],
        "bob's own agent's work"
    );
    let versions = list_page(
        &server,
        &bob,
        &format!("{}/{}/history", knowledge_path(), knowledge_key(1)),
        &[],
    )
    .await;
    assert_eq!(
        versions["items"][0]["provenance"]["mark"],
        "bob's own proposal"
    );
}

#[tokio::test]
async fn approve_person_request_succeeds_when_another_contributor_approves() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[
            ("alice", TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("charlie", TEST_PASSWORD),
        ],
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    for person in ["bob", "charlie"] {
        body(
            request(
                &server,
                &owner,
                Method::POST,
                &format!("{}/members", namespace_space_path("team")),
                json!({"person":person,"role":"contributor"}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
    }
    let bob = login(&server, "bob").await;
    let charlie = login(&server, "charlie").await;
    submit(&server, &bob, creation("Guide")).await;
    assert_eq!(
        approve(&server, &charlie, &request_key(1)).await["decided_by"],
        "charlie"
    );
    assert_eq!(
        entry(&server, &bob, &knowledge_key(1)).await["provenance"]["approved_by"]["name"],
        "charlie"
    );
}

#[tokio::test]
async fn approve_person_request_fails_when_caller_is_agent() {
    let (server, owner) = setup().await;
    submit(&server, &owner, creation("Guide")).await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{}/approve", proposal_path(&server, &request_key(1)).await),
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        read(&server, &owner, &request_key(1)).await["status"],
        "pending"
    );
}

#[tokio::test]
async fn approve_person_request_fails_when_person_is_viewer() {
    let (server, owner) = setup().await;
    submit(&server, &owner, creation("Guide")).await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    for (action, body) in [
        ("approve", json!({"hash":"unread"})),
        ("decline", json!({"hash":"unread","text":"Denied"})),
    ] {
        assert_problem(
            request(
                &server,
                &bob,
                Method::POST,
                &format!("{}/{action}", proposal_path(&server, &request_key(1)).await),
                body,
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
    assert_eq!(
        read(&server, &bob, &request_key(1)).await["status"],
        "pending"
    );
}

#[tokio::test]
async fn approve_person_request_fails_when_rename_target_belongs_to_another_entry() {
    let (server, owner) = setup().await;
    let original = seed(&server, &owner, "Guide").await;
    seed(&server, &owner, "Other").await;
    submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_path":"guide","path":"OTHER","content":"Must not apply"}),
    )
    .await;
    for deleted in [false, true] {
        if deleted {
            body(
                request(
                    &server,
                    &owner,
                    Method::DELETE,
                    &format!("{}/{}?version=1", knowledge_path(), knowledge_key(2)),
                    Value::Null,
                )
                .await,
                StatusCode::OK,
            )
            .await;
        }
        let error = assert_problem(
            request(
                &server,
                &owner,
                Method::POST,
                &format!("{}/approve", proposal_path(&server, &request_key(1)).await),
                json!({"hash":read(&server, &owner, &request_key(1)).await["proposals"][0]["hash"]}),
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.path_taken",
        )
        .await;
        assert!(!error["detail"].as_str().unwrap().contains("roll it back"));
        assert_eq!(
            read(&server, &owner, &request_key(1)).await["status"],
            "pending"
        );
        let mut waiting = original.clone();
        waiting["state"] = json!("change_waiting");
        assert_eq!(
            without_health_fields(entry(&server, &owner, &knowledge_key(1)).await),
            waiting
        );
    }
}

#[tokio::test]
async fn approve_person_request_fails_when_person_request_is_already_decided() {
    let (server, owner) = setup().await;
    submit(&server, &owner, creation("First")).await;
    submit(&server, &owner, creation("Second")).await;
    approve(&server, &owner, &request_key(1)).await;
    reject(&server, &owner, &request_key(2)).await;
    for key in [
        &*request_key(1),
        &*request_key(2),
        "019b0200-0000-7000-8000-000000000099",
        "invalid",
    ] {
        for (action, body) in [
            ("approve", json!({"hash":"unread"})),
            ("decline", json!({"hash":"unread","text":"Again"})),
        ] {
            let (status, code) = if key == request_key(1) || key == request_key(2) {
                (StatusCode::CONFLICT, "request.already_decided")
            } else {
                (StatusCode::NOT_FOUND, "not_found.generic")
            };
            assert_problem(
                request(
                    &server,
                    &owner,
                    Method::POST,
                    &format!("{}/{action}", proposal_path(&server, key).await),
                    body,
                )
                .await,
                status,
                code,
            )
            .await;
        }
    }
    assert_problem(
        request(
            &server,
            &owner,
            Method::GET,
            &by_key(&request_key(99)),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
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
    assert_eq!(read(&server, &bob, &request_key(1)).await, rejected);
    assert_eq!(
        list_page(&server, &owner, &knowledge_path(), &[]).await["items"],
        json!([])
    );
}

#[tokio::test]
async fn reject_person_request_records_optional_structured_reasons() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Reason reader").await;
    let duplicate = seed(&server, &owner, "handbook/onboarding").await;
    let foreign = seed_foreign_knowledge(&server, &owner).await;
    for (index, (reason, label)) in [
        (None, Value::Null),
        (Some("duplicate"), json!("Duplicate of handbook/onboarding")),
        (Some("duplicate"), json!("Duplicate of handbook/onboarding")),
        (Some("duplicate"), json!("Duplicate of handbook/onboarding")),
        (Some("not_true"), json!("Not true")),
        (Some("wrong_place"), json!("Wrong place")),
        (Some("not_needed"), json!("Not needed")),
    ]
    .into_iter()
    .enumerate()
    {
        let initial = submit(&server, &owner, creation(&format!("Proposal {index}"))).await;
        if index == 0 {
            let path = format!(
                "{}/decline",
                proposal_path(&server, initial["key"].as_str().unwrap()).await
            );
            assert_invalid_decline_requests(
                &server,
                &owner,
                &path,
                &initial["proposals"][0]["hash"],
            )
            .await;
            assert_decline_targets(
                &server,
                &owner,
                &path,
                &initial["proposals"][0]["hash"],
                (&duplicate["key"], &foreign["id"]),
            )
            .await;
        }
        let mut input = json!({"hash":initial["proposals"][0]["hash"]});
        if let Some(reason) = reason {
            input["reason"] = json!(reason);
        }
        if reason == Some("duplicate") {
            input["duplicate_of"] = duplicate[if index == 1 {
                "id"
            } else if index == 2 {
                "key"
            } else {
                "path"
            }]
            .clone();
        }
        let result = decline_code(&server, &owner, &initial["proposals"][0], input).await;
        assert_eq!(result["proposals"][0]["reject_reason"], label);
        assert_eq!(result["proposals"][0]["decline_reason"], json!(reason));
        assert_decline_readback(&server, &owner, &agent, &initial, &result).await;
    }
}

async fn assert_invalid_decline_requests(
    server: &Server,
    owner: &Value,
    decline_path: &str,
    hash: &Value,
) {
    for field in ["reason", "duplicate_of", "text"] {
        assert_problem(
            request(
                server,
                owner,
                Method::POST,
                decline_path,
                json!({"hash":"unread",(field):Value::Null}),
            )
            .await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
    for body in [
        json!({}),
        json!({"hash":"unread","text":""}),
        json!({"hash":"unread","text":" "}),
        json!({"hash":hash,"text":"a".repeat(2001)}),
    ] {
        assert_problem(
            request(server, owner, Method::POST, decline_path, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let problem = assert_problem(
        request(
            server,
            owner,
            Method::POST,
            decline_path,
            json!({"hash":"unread","text":"Reason\0"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "text");
    assert_eq!(
        problem["errors"][0]["detail"],
        "Provide nonempty text without NUL bytes."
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
async fn approve_person_request_adds_version_with_approver_and_person_request() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let before = versions(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(before.as_array().unwrap().len(), 1);
    assert_version(&before[0], 1, "content", "alice", None);
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let task = create_task(&server, &agent, "team", "Revise guide").await;
    let person_request = body(request(&server, &agent, Method::POST, &submit_path(),
            batch(with_task(json!({"action":"change","version":1,"rationale":"Improve the guide","target_key":knowledge_key(1),"summary":"Approved summary","content":"Approved content"}), &task))).await,
        StatusCode::CREATED).await;
    assert_eq!(person_request["requested_by"], "alice");
    assert_eq!(person_request["task_title"], "Revise guide");
    assert_eq!(
        approve(&server, &bob, &request_key(1)).await["decided_by"],
        "bob"
    );
    let latest = entry(&server, &agent, &knowledge_key(1)).await;
    assert_eq!(latest["content"], "Approved content");
    assert_eq!(latest["summary"], "Approved summary");
    let history = versions(&server, &bob, &knowledge_key(1)).await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_version(&history[0], 2, "content", "bob", Some(&request_key(1)));
    assert_eq!(history[0]["provenance"]["at"], latest["provenance"]["at"]);
    assert_eq!(history[1], before[0]);
    assert_eq!(
        prior_entry(&server, &bob, &knowledge_key(1), 1).await["content"],
        "Content"
    );
}

#[tokio::test]
async fn approve_person_request_applies_reconciled_content_after_revision() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_path":"guide","content":"Proposed content"}),
    )
    .await;
    change_entry(
        &server,
        &owner,
        &knowledge_key(1),
        json!({"content":"Intervening content","summary":"Current summary"}),
    )
    .await;
    let before = versions(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(before.as_array().unwrap().len(), 2);
    assert_version(&before[0], 2, "content", "alice", None);
    assert_eq!(
        read(&server, &owner, &request_key(1)).await["proposals"][0]["outdated"],
        true
    );
    assert_problem(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{}/approve", proposal_path(&server, &request_key(1)).await),
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    revise(
        &server,
        &owner,
        &request_key(1),
        json!({"content":"Proposed content"}),
    )
    .await;
    approve_revision(&server, &owner, &request_key(1), 2).await;
    let latest = entry(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(latest["content"], "Proposed content");
    assert_eq!(latest["summary"], "Current summary");
    let history = versions(&server, &owner, &knowledge_key(1)).await;
    assert_eq!(history.as_array().unwrap().len(), 3);
    assert_version(&history[0], 3, "content", "alice", Some(&request_key(1)));
    assert_eq!(
        &history.as_array().unwrap()[1..],
        before.as_array().unwrap()
    );
    let intervening = prior_entry(&server, &owner, &knowledge_key(1), 2).await;
    assert_eq!(intervening["content"], "Intervening content");
    assert_eq!(intervening["summary"], "Current summary");
    assert_eq!(
        prior_entry(&server, &owner, &knowledge_key(1), 1).await["content"],
        "Content"
    );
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
async fn propose_create_refuses_name_of_live_or_deleted_entry() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    for deleted in [false, true] {
        if deleted {
            delete_entry(&server, &owner, &knowledge_key(1)).await;
        }
        let current = entry(&server, &owner, &knowledge_key(1)).await;
        let history = versions(&server, &owner, &knowledge_key(1)).await;
        assert_problem(
            request(
                &server,
                &owner,
                Method::POST,
                &submit_path(),
                batch(creation("GUIDE")),
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.path_taken",
        )
        .await;
        assert_eq!(entry(&server, &owner, &knowledge_key(1)).await, current);
        assert_eq!(versions(&server, &owner, &knowledge_key(1)).await, history);
        assert_eq!(
            list_page(&server, &owner, &requests_path(), &[]).await["items"],
            json!([])
        );
    }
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

async fn assert_proposal_text_limits(server: &Server, owner: &Value) {
    let pending = submit(server, owner, creation("Proposed")).await;
    let path = format!("{}/revisions", by_key(pending["key"].as_str().unwrap()));
    for (extra, field, detail) in text_refusals() {
        for action in ["create", "change", "revise"] {
            let mut input = if action == "revise" {
                json!({"proposal_id":pending["proposals"][0]["id"]})
            } else if action == "change" {
                json!({"action":"change","version":1,"target_key":knowledge_key(1)})
            } else {
                creation("Unused")
            };
            input
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let (target, input) = if action == "revise" {
                (path.clone(), input)
            } else {
                (submit_path(), batch(input))
            };
            let problem = assert_problem(
                request(server, owner, Method::POST, &target, input).await,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await;
            assert_eq!(
                problem["errors"][0],
                json!({"field":field,"code":"invalid","detail":detail})
            );
        }
    }
    assert_eq!(
        read(server, owner, pending["key"].as_str().unwrap()).await,
        pending
    );
    let requests = list_page(server, owner, &requests_path(), &[]).await;
    assert_eq!(requests["items"].as_array().unwrap().len(), 1);
}

async fn assert_proposal_text_successes(server: &Server, owner: &Value) {
    for (ch, replacement) in [("a", "b"), ("🚀", "é")] {
        let creation = json!({"action":"create","path":format!("Guide-{ch}"),"summary":ch,"content":ch.repeat(50_000)});
        let created = submit(server, owner, creation).await;
        let key = created["key"].as_str().unwrap();
        let stored = read(server, owner, key).await;
        assert_eq!(stored["proposals"][0]["new_summary"], ch);
        assert_eq!(stored["proposals"][0]["new_content"], ch.repeat(50_000));
        let input = json!({"summary":ch.repeat(120),"content":format!("{replacement}{}", ch.repeat(49_999))});
        let revised = revise(server, owner, key, input.clone()).await;
        let stored = read(server, owner, key).await;
        assert_eq!(stored["proposals"], revised["proposals"]);
        assert_eq!(stored["proposals"][0]["new_summary"], input["summary"]);
        assert_eq!(stored["proposals"][0]["new_content"], input["content"]);
        approve_revision(server, owner, key, 2).await;
        let applied = entry(
            server,
            owner,
            stored["proposals"][0]["new_path"].as_str().unwrap(),
        )
        .await;
        assert_eq!(applied["summary"], input["summary"]);
        assert_eq!(applied["content"], input["content"]);
    }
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

fn rationale_field(caller_index: usize) -> String {
    if caller_index == 1 {
        format!(",\"rationale\":\"{}\"", "\\ud83d\\ude80".repeat(200))
    } else {
        String::new()
    }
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

async fn assert_proposal_body(server: &Server, owner: &Value, caller: &Value, body: String) {
    let padded = format!("{body}{}", " ".repeat(BODY_LIMIT - body.len()));
    let result = helpers::body(
        raw(server, caller, &submit_path(), padded).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        result["proposals"].as_array().unwrap().last().unwrap()["new_content"],
        "a".repeat(50_000)
    );
    assert_eq!(
        read(server, owner, result["key"].as_str().unwrap()).await["proposals"][0]["new_summary"],
        "\u{1f680}".repeat(120)
    );
    assert_problem(
        raw(
            server,
            caller,
            &submit_path(),
            format!("{body}{}", " ".repeat(BODY_LIMIT + 1 - body.len())),
        )
        .await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "validation.payload_too_large",
    )
    .await;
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

async fn assert_decline_targets(
    server: &Server,
    owner: &Value,
    path: &str,
    hash: &Value,
    (same, other): (&Value, &Value),
) {
    for (input, field) in [
        (json!({"hash":hash,"reason":"duplicate"}), "duplicate_of"),
        (
            json!({"hash":hash,"reason":"not_needed","duplicate_of":same}),
            "duplicate_of",
        ),
        (
            json!({"hash":hash,"reason":"duplicate","duplicate_of":"Missing entry"}),
            "duplicate_of",
        ),
        (
            json!({"hash":hash,"reason":"duplicate","duplicate_of":other}),
            "duplicate_of",
        ),
        (json!({"hash":hash,"reason":"unknown"}), "reason"),
        (json!({"hash":""}), "hash"),
    ] {
        let problem = assert_problem(
            request(server, owner, Method::POST, path, input).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
    }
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

async fn assert_decline_readback(
    server: &Server,
    owner: &Value,
    agent: &Value,
    initial: &Value,
    result: &Value,
) {
    let mcp = call(
        server,
        agent,
        "get_request",
        json!({"request_id":initial["id"]}),
    )
    .await;
    for field in [
        "hash",
        "status",
        "reject_reason",
        "decline_reason",
        "decline_duplicate_of",
    ] {
        assert_eq!(mcp["proposals"][0][field], result["proposals"][0][field]);
    }

    assert_eq!(
        read(server, owner, initial["key"].as_str().unwrap()).await,
        *result
    );
}

async fn seed_foreign_knowledge(server: &Server, owner: &Value) -> Value {
    create_space(server, owner, "Other").await;
    body(
        request(
            server,
            owner,
            Method::POST,
            &format!("{}/knowledge", namespace_space_path("other")),
            json!({"path":"Foreign","summary":"Foreign","content":"Body"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

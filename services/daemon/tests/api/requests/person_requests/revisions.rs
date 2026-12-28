use crate::knowledge::helpers::{mark, without_health_fields};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, call, call_error, create_password_session_ok,
    knowledge_key, list_page, login, millis, named_agent_id, namespace_path, namespace_space_path,
    request, request_key, without_marks,
};
use crate::tasks::helpers::{create as create_task, space_member};

use super::arrivals::{connect_shared_agent, pending_second_join};
use super::helpers::*;
use crate::idempotency;

#[tokio::test]
async fn revise_request_keeps_key_and_allows_only_the_proposing_agent() {
    let (server, person) = setup().await;
    let author = authorize_for(&server, &person, "Submitting agent").await;
    let peer = authorize_for(&server, &person, "Revising agent").await;
    let task = create_task(&server, &author, "team", "Review guide").await;
    let first = call(&server, &author, "propose_knowledge", json!({"rationale":"Improve the guide",
        "task_id":task["task_id"],"action":"create","path":"Guide","name":"Custom guide","summary":"Summary","content":format!("sk-{}", "1234567890abcdefghijkl")
    })).await;
    assert_eq!(first["proposals"][0]["revision"], 1);
    assert!(first.get("was_outdated").is_none());
    assert_eq!(first["proposals"][0]["reviser_agent_name"], Value::Null);
    refuse_non_proposers(&server, &person, &peer, &first).await;
    let second = revise(
        &server,
        &author,
        &request_key(1),
        json!({"summary":"password=secret12"}),
    )
    .await;
    assert_own_revision(&second);
    let mut third = call(
        &server,
        &author,
        "revise_request",
        json!({
            "request_id":first["id"],"proposal_id":first["proposals"][0]["id"],"path":"Revised guide","name":null,"content":format!("Bearer {}\u{200B}\u{2060}", "abcdefghijklmnop")
        }),
    )
    .await;
    assert_eq!(
        second["removed"],
        json!(["1 secret removed from R-1's proposal; rotate it."])
    );
    assert_eq!(
        third.as_object_mut().unwrap().remove("removed"),
        Some(json!([
            "1 secret removed from R-1's proposal; rotate it.",
            "Hidden text removed from R-1's proposal: 2 zero-width characters."
        ]))
    );
    assert_eq!(
        third["proposals"][0]["rationale"],
        first["proposals"][0]["rationale"]
    );
    assert_eq!(third["key"], first["key"]);
    assert_eq!(third["proposals"][0]["target"]["title"], "Revised guide");
    assert_eq!(third["proposals"][0]["new_name"], Value::Null);
    assert_eq!(third["proposals"][0]["revision"], 3);
    assert_eq!(third["requester_agent_name"], "Submitting agent");
    assert_eq!(
        third["proposals"][0]["reviser_agent_name"],
        "Submitting agent"
    );
    let arrived = third.as_object_mut().unwrap().remove("arrived").unwrap();
    assert_eq!(arrived["items"].as_array().unwrap().len(), 2, "{arrived}");
    assert_final_revision(&server, &person, &peer, &first, &third).await;
    server.stop().await;
}

async fn assert_final_revision(
    server: &Server,
    person: &Value,
    peer: &Value,
    first: &Value,
    third: &Value,
) {
    assert_eq!(
        first["removed"],
        json!(["1 secret removed from R-1's proposal; rotate it."])
    );
    assert_eq!(
        first["proposals"][0]["new_content"],
        "[secret removed by Lorebay]"
    );
    assert_eq!(
        third["proposals"][0]["new_summary"],
        "password=[secret removed by Lorebay]"
    );
    let web_record = read(server, person, &request_key(1)).await;
    assert_mcp_revision_record(server, &web_record, third, false, &first["from_task_id"]);
    assert_list_attribution(server, peer, third).await;
    let (bot, kept) = assert_kept_revisions(server, person, third).await;
    refuse_other_decisions(server, person, &web_record).await;
    let approved = approve_revision(server, person, &request_key(1), 3).await;
    assert_eq!(approved["proposals"][0]["status"], "approved");
    assert_eq!(
        entry(server, person, &knowledge_key(1)).await["content"],
        "Bearer [secret removed by Lorebay]"
    );

    refuse_decided_revision(server, peer, first).await;
    assert_clear_and_keep_name_preview(server, person).await;
    assert_disconnected_bot_learns_nothing(server, person, &bot, &kept).await;
}

// Still active elsewhere, the bot passes the server's caller check and reaches the read's own.
async fn assert_disconnected_bot_learns_nothing(
    server: &Server,
    person: &Value,
    bot: &Value,
    path: &str,
) {
    pending_second_join(server, person, (bot, "Shared bot")).await;
    let agent = named_agent_id(server, bot).await;
    let member = format!("{}/agents/{agent}", namespace_space_path("team"));
    let removed = request(
        server,
        person,
        Method::DELETE,
        &member,
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let response = request(server, bot, Method::GET, path, Value::Null).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
}

// Returns a team bot and the path it may not read, to ask again once it is disconnected.
async fn assert_kept_revisions(server: &Server, person: &Value, third: &Value) -> (Value, String) {
    let path = format!("{}/revisions", by_key(&request_key(1)));
    let proposal = third["proposals"][0]["id"].as_str().unwrap();
    let kept = list_page(server, person, &path, &[("proposal_id", proposal)]).await;
    let items = kept["items"].as_array().unwrap();
    let revisions: Vec<_> = items.iter().map(|item| &item["revision"]).collect();
    assert_eq!(revisions, [3, 2, 1]);
    assert_eq!(items[0]["author"]["name"], "alice");
    assert_eq!(items[0]["agent"]["name"], "Submitting agent");
    assert!(third["short_link"].is_string());
    assert_eq!(items[0]["short_link"], third["short_link"]);
    assert_eq!(items[0]["at"], third["proposals"][0]["revised_at"]);
    assert_eq!(items[2]["content"], "[secret removed by Lorebay]");

    let outsider = login(server, "bob").await;
    let bot = connect_shared_agent(server, person).await;
    let blank = format!("{path}?proposal_id=%20");
    for missing in [&path, &blank] {
        let response = request(server, person, Method::GET, missing, Value::Null).await;
        assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        let response = request(server, &outsider, Method::GET, missing, Value::Null).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    let page = list_page(
        server,
        person,
        &path,
        &[("proposal_id", proposal), ("limit", "1")],
    )
    .await;
    let cursor = URL_SAFE_NO_PAD
        .decode(page["next_cursor"].as_str().unwrap())
        .unwrap();
    let cursor = String::from_utf8(cursor).unwrap();
    let (position, _) = cursor.rsplit_once('\n').unwrap();
    let forged = URL_SAFE_NO_PAD.encode(format!("{position}\ni0"));
    let forged = format!("{path}?proposal_id={proposal}&cursor={forged}");
    let response = request(server, person, Method::GET, &forged, Value::Null).await;
    assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;

    let path = format!("{path}?proposal_id={proposal}");
    for caller in [&outsider, &bot] {
        let response = request(server, caller, Method::GET, &path, Value::Null).await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    (bot, path)
}

async fn assert_clear_and_keep_name_preview(server: &Server, person: &Value) {
    let custom = body(
        request(
            server,
            person,
            Method::POST,
            &knowledge_path(),
            json!({"path":"custom/guide.md","name":"Custom title","summary":"Initial","content":"Body"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let key = custom["key"].as_str().unwrap();
    let keep = submit(
        server,
        person,
        json!({"action":"change","version":1,"target_key":key,"summary":"Keep summary"}),
    )
    .await;
    let keep_read = read(server, person, keep["key"].as_str().unwrap()).await;
    assert_eq!(keep_read["proposals"][0]["clear_name"], false);
    assert_eq!(keep_read["proposals"][0]["new_name"], Value::Null);
    approve(server, person, keep["key"].as_str().unwrap()).await;
    assert_eq!(entry(server, person, key).await["name"], "Custom title");

    let clear = submit(
        server,
        person,
        json!({"action":"change","version":2,"target_key":key,"name":null,"summary":"Clear summary"}),
    )
    .await;
    let clear_read = read(server, person, clear["key"].as_str().unwrap()).await;
    assert_eq!(clear_read["proposals"][0]["clear_name"], true);
    assert_eq!(clear_read["proposals"][0]["new_name"], Value::Null);
    approve(server, person, clear["key"].as_str().unwrap()).await;
    assert_eq!(entry(server, person, key).await["name"], "Guide.md");
}

async fn refuse_decided_revision(server: &Server, peer: &Value, first: &Value) {
    assert_eq!(
        call_error(
            server,
            peer,
            "revise_request",
            json!({"request_id":first["id"],"proposal_id":first["proposals"][0]["id"]})
        )
        .await["code"],
        "person_request.decided"
    );
}

#[tokio::test]
async fn approve_request_refuses_changed_content_summary_and_name_until_revised() {
    let (server, person) = setup_without_step_up().await;
    let agent = authorize_for(&server, &person, "Reconciler").await;
    seed(&server, &person, "Guide").await;
    for (index, (mut proposal, changes)) in [
        (
            json!({"content":"Proposed"}),
            json!({"content":"Concurrent content"}),
        ),
        (
            json!({"summary":"Proposed summary"}),
            json!({"summary":"Concurrent summary"}),
        ),
        (
            json!({"path":"Proposed guide"}),
            json!({"path":"Renamed guide"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let key = request_key(index + 1);
        proposal["action"] = json!("change");
        proposal["target_key"] = json!(knowledge_key(1));
        proposal["version"] = entry(&server, &person, &knowledge_key(1)).await["version"].clone();
        let initial = submit(&server, &person, proposal).await;
        let current = change_entry(&server, &person, &knowledge_key(1), changes).await;
        let outdated = read(&server, &person, &key).await;
        assert_eq!(outdated["proposals"][0]["outdated"], true);
        let listed = call(
            &server,
            &agent,
            "list_requests",
            json!({"space_id":server.space_id(),"status":"pending"}),
        )
        .await;
        assert_eq!(listed["items"][0]["proposals"][0]["outdated"], true);
        refuse_outdated(&server, &person, &key).await;
        assert_eq!(
            without_health_fields(entry(&server, &person, &knowledge_key(1)).await),
            current
        );
        assert_eq!(read(&server, &person, &key).await, outdated);
        assert_eq!(call_error(&server, &agent, "revise_request", json!({"request_id":initial["id"],"proposal_id":initial["proposals"][0]["id"],"content":"Forbidden"})).await["code"], "access.role_not_allowed");
        let revised = revise(&server, &person, &key, json!({"content":"Reconciled"})).await;
        assert_eq!(revised["proposals"][0]["revision"], 2);
        assert_eq!(revised["proposals"][0]["base_version"], current["version"]);
        assert_eq!(revised["proposals"][0]["base_path"], current["path"]);
        assert_eq!(revised["proposals"][0]["outdated"], false);
        assert_eq!(revised["was_outdated"], true);
        assert_eq!(revised["key"], initial["key"]);
        let approved = approve_revision(&server, &person, &key, 2).await;
        assert_eq!(approved["proposals"][0]["status"], "approved");
        assert_eq!(
            entry(&server, &person, &knowledge_key(1)).await["content"],
            "Reconciled"
        );
    }

    refuse_marked_proposals(&server, &person).await;
    server.stop().await;
}

async fn refuse_marked_proposals(server: &Server, person: &Value) {
    let web = create_password_session_ok(server, DEVICE_A).await;
    let web_token = web["access_token"].as_str().unwrap();
    let agent = authorize_for(server, person, "Reviewer").await;
    for action in ["change", "delete"] {
        assert_marked_proposal_action(server, person, web_token, &agent, action).await;
    }
}

async fn assert_marked_proposal_action(
    server: &Server,
    person: &Value,
    web_token: &str,
    agent: &Value,
    action: &str,
) {
    let version = entry(server, person, &knowledge_key(1)).await["version"].clone();
    let mut input = json!({"action":action,"target_key":knowledge_key(1),"version":version});
    if action == "change" {
        input["content"] = json!("Forbidden");
    }
    let proposed = submit(server, person, input).await;
    let path = format!("{}/{}", knowledge_path(), knowledge_key(1));
    let marked = mark(server, person, &path, true).await;
    let before = entry(server, person, &knowledge_key(1)).await;
    let proposal_id = proposed["proposals"][0]["id"].as_str().unwrap();
    let request_key = proposed["key"].as_str().unwrap();
    let approve_path = format!("{}/proposals/{proposal_id}/approve", knowledge_path());
    if action == "delete" {
        assert_approve_conflict(
            server,
            person,
            &approve_path,
            "knowledge.proposal_out_of_date",
        )
        .await;
        revise(server, person, request_key, json!({})).await;
    }
    let updated_hash = assert_marked_proposal_read(server, person, request_key).await;
    let stale =
        assert_approve_conflict(server, person, &approve_path, "knowledge.proposal_changed").await;
    assert_eq!(stale["proposal"]["hash"].as_str().unwrap(), updated_hash);

    assert_waiting_rule_approval(
        server,
        person,
        web_token,
        agent,
        (
            &approve_path,
            &updated_hash,
            proposed["id"].as_str().unwrap(),
        ),
    )
    .await;
    assert_eq!(entry(server, person, &knowledge_key(1)).await, before);
    assert_eq!(
        read(server, person, request_key).await["proposals"][0]["status"],
        "pending"
    );
    assert_eq!(before["version"], marked["version"]);
    if action == "delete" {
        decline_marked_proposal(server, person, proposal_id, &updated_hash).await;
    }
    mark(server, person, &path, false).await;
}

async fn decline_marked_proposal(server: &Server, person: &Value, proposal_id: &str, hash: &str) {
    let declined = body(
        request(
            server,
            person,
            Method::POST,
            &format!("{}/proposals/{proposal_id}/decline", knowledge_path()),
            json!({"hash": hash}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(declined["proposals"][0]["status"], "rejected");
}

async fn assert_approve_conflict(
    server: &Server,
    person: &Value,
    approve_path: &str,
    code: &str,
) -> Value {
    assert_problem(
        request(
            server,
            person,
            Method::POST,
            approve_path,
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::CONFLICT,
        code,
    )
    .await
}

async fn assert_marked_proposal_read(server: &Server, person: &Value, request_key: &str) -> String {
    let current = read(server, person, request_key).await;
    assert_eq!(current["proposals"][0]["rule_change"], true);
    assert!(current["proposals"][0]["new_rule"].is_null());
    assert_eq!(
        current["proposals"][0]["decisions"][0]["requires_step_up"],
        true
    );
    assert_eq!(
        current["proposals"][0]["decisions"][0]["channel_limit"],
        "step_up_page"
    );
    assert_eq!(
        current["proposals"][0]["decisions"][1]["requires_step_up"],
        false
    );
    assert_eq!(
        current["proposals"][0]["decisions"][1]["channel_limit"],
        "ordinary"
    );
    current["proposals"][0]["hash"].as_str().unwrap().to_owned()
}

async fn assert_waiting_rule_approval(
    server: &Server,
    person: &Value,
    web_token: &str,
    agent: &Value,
    (approve_path, hash, request_id): (&str, &str, &str),
) {
    let key = uuid::Uuid::now_v7().to_string();
    for attempt in 0..2 {
        let response = idempotency::send(
            server,
            person,
            (Method::POST, approve_path, &key),
            json!({"hash": hash}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED, "attempt {attempt}");
        let waiting = response.json::<Value>().await.unwrap();
        assert_eq!(waiting["outcome"], "waiting");
        assert_eq!(waiting["waiting_on"], "alice");
        assert_eq!(waiting["request_id"], request_id);
        assert!(
            waiting["detail"]
                .as_str()
                .is_some_and(|d| d.contains("can't be approved here"))
        );
        assert!(waiting.get("destination").is_none());
        let own = namespace_path(&format!("/requests/{request_id}"));
        let own = list_page(server, person, &own, &[]).await;
        assert!(own["short_link"].is_string());
        assert_eq!(waiting["short_link"], own["short_link"]);
    }
    let web_response = server
        .internal(Method::POST, approve_path, "127.0.0.1")
        .bearer_auth(web_token)
        .json(&json!({"hash": hash}))
        .send()
        .await
        .unwrap();
    assert_eq!(web_response.status(), StatusCode::ACCEPTED);
    let web_waiting = web_response.json::<Value>().await.unwrap();
    assert_eq!(web_waiting["outcome"], "waiting");
    assert!(web_waiting.get("destination").is_none());

    let refused = assert_problem(
        request(
            server,
            agent,
            Method::POST,
            approve_path,
            json!({"hash": hash, "quote":"Please approve this Rule change."}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.contains("Rule changes can't be approved here yet"),
        "{detail}"
    );
}

#[tokio::test]
async fn approve_create_refuses_taken_name_and_revise_delete_refreshes_snapshot() {
    let first = request_key(1);
    let second = request_key(2);
    let key = knowledge_key(1);
    let (server, person) = setup().await;
    submit(&server, &person, creation("Guide")).await;
    assert_problem(
        request(
            &server,
            &person,
            Method::POST,
            &knowledge_path(),
            json!({"path":"GUIDE","summary":"Summary","content":"Content"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.path_taken",
    )
    .await;
    let unchanged = revise(&server, &person, &first, json!({})).await;
    assert_eq!(unchanged["was_outdated"], false);
    let renamed = revise(&server, &person, &first, json!({"path":"Available"})).await;
    assert_eq!(renamed["was_outdated"], false);
    assert_eq!(renamed["target"]["key"], knowledge_key(1));
    assert_eq!(renamed["target"]["id"], unchanged["target"]["id"]);
    assert_eq!(
        seed(&server, &person, "GUIDE").await["key"],
        knowledge_key(2)
    );
    approve_revision(&server, &person, &first, 3).await;
    assert_delete_proposal_hash_and_refresh(&server, &person, &second, &key).await;
    server.stop().await;
}

async fn assert_delete_proposal_hash_and_refresh(
    server: &Server,
    person: &Value,
    person_request: &str,
    entry_key: &str,
) {
    let deleted = submit(
        server,
        person,
        json!({"action":"delete","version":1,"target_key":entry_key}),
    )
    .await;
    assert_eq!(
        deleted["proposals"][0]["hash"],
        lorebay_types::sha256_hex(
            r#"{"action":"delete","base_version":1,"name":"Available","path":"Available","rule":false}"#
        )
    );
    change_entry(server, person, entry_key, json!({"summary":"Changed"})).await;
    assert_problem(
        request(
            server,
            person,
            Method::POST,
            &format!("{}/approve", proposal_path(server, person_request).await),
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    let refreshed = revise(server, person, person_request, json!({})).await;
    assert_eq!(refreshed["was_outdated"], true);
    assert_eq!(refreshed["proposals"][0]["outdated"], false);
    assert_eq!(
        refreshed["proposals"][0]["hash"],
        lorebay_types::sha256_hex(
            r#"{"action":"delete","base_version":2,"name":"Available","path":"Available","rule":false}"#
        )
    );
    approve_revision(server, person, person_request, 2).await;
    assert_eq!(entry(server, person, entry_key).await["kind"], "deletion");
}

#[tokio::test]
async fn revise_request_reports_outdated_change_through_web_api() {
    let (server, person) = setup().await;
    seed(&server, &person, "Guide").await;
    submit(
        &server,
        &person,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Proposal"}),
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
    assert_eq!(revised["proposals"][0]["outdated"], false);
    assert_eq!(revised["proposals"][0]["base_version"], current["version"]);
    assert_eq!(
        revised.as_object_mut().unwrap().remove("proposal_id"),
        Some(revised["proposals"][0]["id"].clone())
    );
    assert_eq!(read(&server, &person, &request_key(1)).await, revised);
    let refreshed = revise(&server, &person, &request_key(1), json!({})).await;
    assert_eq!(refreshed["was_outdated"], false);
    assert_eq!(refreshed["proposals"][0]["outdated"], false);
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
    let mut content = creation("Guide");
    content["rationale"] = json!("Improve the guide");
    let submitted = submit(&server, &agent, content).await;
    let submitted = read(&server, &person, submitted["key"].as_str().unwrap()).await;
    let original = seed(&server, &person, "Taken").await;
    let error = call_error(&server, &agent, "revise_request",
        json!({"request_id":submitted["id"],"proposal_id":submitted["proposals"][0]["id"],"path":"TAKEN"})).await;
    assert_eq!(error["code"], "knowledge.name_taken");
    assert_eq!(read(&server, &person, &request_key(1)).await, submitted);
    let renamed = call(
        &server,
        &agent,
        "revise_request",
        json!({
            "request_id":submitted["id"],"proposal_id":submitted["proposals"][0]["id"],"path":"Available"
        }),
    )
    .await;
    assert_eq!(renamed["proposals"][0]["outdated"], false);
    let web_record = read(&server, &person, &request_key(1)).await;
    assert_mcp_revision_record(&server, &web_record, &renamed, false, &Value::Null);
    assert_eq!(
        without_health_fields(entry(&server, &person, &knowledge_key(2)).await),
        original
    );
    approve_revision(&server, &person, &request_key(1), 2).await;
    assert_eq!(
        entry(&server, &person, &knowledge_key(1)).await["path"],
        "Available"
    );
    server.stop().await;
}

#[tokio::test]
async fn direct_knowledge_writes_refuse_prior_version_and_apply_nothing() {
    let (server, person) = setup().await;
    seed(&server, &person, "Guide").await;
    let current = change_entry(
        &server,
        &person,
        &knowledge_key(1),
        json!({"content":"Current"}),
    )
    .await;
    let path = format!("{}/{}", knowledge_path(), knowledge_key(1));
    for (method, suffix, body) in [
        (
            Method::PATCH,
            "",
            json!({"version":1,"name":"Must not apply","content":"Lost"}),
        ),
        (Method::DELETE, "?version=1", Value::Null),
        (Method::POST, "/restore", json!({"from":1,"version":1})),
        (Method::POST, "/rule", json!({"version":1,"rule":true})),
    ] {
        assert_problem(
            request(&server, &person, method, &format!("{path}{suffix}"), body).await,
            StatusCode::CONFLICT,
            "knowledge.version_changed",
        )
        .await;
        assert_eq!(
            without_health_fields(entry(&server, &person, &knowledge_key(1)).await),
            current
        );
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
    let restored = body(
        request(
            &server,
            &person,
            Method::POST,
            &format!("{path}/restore"),
            json!({"from":1,"version":2}),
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
        let problem = assert_problem(
            request(
                server,
                person,
                Method::POST,
                &format!("{}/{action}", proposal_path(server, &request_key(1)).await),
                if action == "approve" {
                    json!({"hash":"unread"})
                } else {
                    json!({"hash":"unread","text":"Old decision"})
                },
            )
            .await,
            StatusCode::CONFLICT,
            "knowledge.proposal_changed",
        )
        .await;
        assert!(problem["proposal"]["difference"].is_array());
        let mut returned = problem["proposal"].clone();
        returned.as_object_mut().unwrap().remove("difference");
        assert_eq!(returned, third["proposals"][0]);
    }
    assert_eq!(read(server, person, &request_key(1)).await, *third);
    assert_eq!(
        list_page(server, person, &knowledge_path(), &[]).await["items"],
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
            json!({"proposal_id":third["proposals"][0]["id"],"content":"Forbidden"}),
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
            json!({"request_id":third["id"],"proposal_id":third["proposals"][0]["id"],"content":"Forbidden"})
        )
        .await["code"],
        "access.role_not_allowed"
    );
}

async fn refuse_missing_versions(server: &Server, person: &Value, path: &str) {
    for (method, suffix, body) in [
        (Method::PATCH, "", json!({"content":"Missing version"})),
        (Method::DELETE, "", Value::Null),
        (Method::POST, "/restore", json!({"version":1})),
    ] {
        assert_problem(
            request(server, person, method, &format!("{path}{suffix}"), body).await,
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        )
        .await;
    }
}

fn assert_mcp_revision_record(
    server: &Server,
    web_record: &Value,
    mcp_record: &Value,
    was_outdated: bool,
    from_task_id: &Value,
) {
    let mut expected = without_marks(web_record.clone());
    expected["space"] = json!({
        "id": server.space_id(), "slug": "team", "name": "Team",
        "state": "active", "archived_by": null, "archived_at": null, "hold": null,
    });
    expected["from_task_id"] = from_task_id.clone();
    expected["was_outdated"] = json!(was_outdated);
    expected["proposal_id"] = web_record["proposals"][0]["id"].clone();
    expected["decisions"] = json!([]);
    assert!(expected["target"]["short_link"].is_string());
    expected["target"]["short_link"] = Value::Null;
    for child in expected["proposals"].as_array_mut().unwrap() {
        child["decisions"] = json!([]);
        assert!(child["target"]["short_link"].is_string());
        child["target"]["short_link"] = Value::Null;
    }
    for word in expected["words"]["proposals"].as_array_mut().unwrap() {
        assert!(word["target"]["short_link"].is_string());
        word["target"]["short_link"] = Value::Null;
    }
    assert_eq!(&expected, mcp_record);
}

async fn assert_list_attribution(server: &Server, peer: &Value, third: &Value) {
    let listed = call(
        server,
        peer,
        "list_requests",
        json!({"space_id":server.space_id()}),
    )
    .await;
    let item = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == third["id"])
        .unwrap();
    assert!(item.get("was_outdated").is_none());
    for field in [
        "revision",
        "outdated",
        "requester_agent_name",
        "reviser_agent_name",
        "revised_by",
        "revised_at",
    ] {
        assert_eq!(item["proposals"][0][field], third["proposals"][0][field]);
    }
}

async fn refuse_outdated(server: &Server, person: &Value, key: &str) {
    let problem = assert_problem(
        request(
            server,
            person,
            Method::POST,
            &format!("{}/approve", proposal_path(server, key).await),
            json!({"hash":"unread"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_out_of_date",
    )
    .await;
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("Needs redoing · the entry changed since")
    );
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("written for version")
    );
}

async fn refuse_non_proposers(server: &Server, person: &Value, peer: &Value, first: &Value) {
    let unchanged = read(server, person, first["key"].as_str().unwrap()).await;
    let changes = json!({"proposal_id":first["proposals"][0]["id"],"content":"Forbidden"});
    let path = format!("{}/revisions", by_key(first["key"].as_str().unwrap()));
    for (caller, rationale) in [(person, None), (peer, Some("Improve the guide"))] {
        let key = uuid::Uuid::now_v7().to_string();
        for keyed in [false, true] {
            let response = if keyed {
                idempotency::send(server, caller, (Method::POST, &path, &key), changes.clone())
                    .await
            } else {
                request(server, caller, Method::POST, &path, changes.clone()).await
            };
            assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
            assert_eq!(
                read(server, person, first["key"].as_str().unwrap()).await["proposals"],
                unchanged["proposals"]
            );
        }
        assert_refused_revision_key_reusable(server, caller, &key, rationale).await;
    }
    assert_eq!(call_error(server, peer, "revise_request", json!({"request_id":first["id"],"proposal_id":first["proposals"][0]["id"],"content":"Forbidden"})).await["code"], "access.role_not_allowed");
}

fn assert_own_revision(second: &Value) {
    assert_eq!(second["proposals"][0]["revision"], 2);
    assert_eq!(second["proposals"][0]["target"]["title"], "Custom guide");
    assert_eq!(second["was_outdated"], false);
    assert_eq!(second["proposals"][0]["outdated"], false);
    assert_eq!(second["proposals"][0]["revised_by"], "alice");
    assert_eq!(
        second["proposals"][0]["reviser_agent_name"],
        "Submitting agent"
    );
    assert!(
        millis(&second["proposals"][0]["revised_at"])
            .as_i64()
            .unwrap()
            > 0
    );
}

async fn assert_refused_revision_key_reusable(
    server: &Server,
    caller: &Value,
    key: &str,
    rationale: Option<&str>,
) {
    let mut proposal = creation(&format!("Own {key}"));
    if let Some(rationale) = rationale {
        proposal["rationale"] = json!(rationale);
    }
    let own = submit(server, caller, proposal).await;
    let path = format!("{}/revisions", by_key(own["key"].as_str().unwrap()));
    let response = idempotency::send(
        server,
        caller,
        (Method::POST, &path, key),
        json!({"proposal_id":own["proposals"][0]["id"],"content":"Own revision"}),
    )
    .await;
    let revised = body(response, StatusCode::CREATED).await;
    assert_eq!(revised["proposals"][0]["revision"], 2);
    assert_eq!(revised["proposals"][0]["new_content"], "Own revision");
}

const PASSAGE_MERGE_CASES: [(&str, &str, Option<&str>); 5] = [
    (
        "Changed first\nMiddle\nLast\n",
        "First\nMiddle\nChanged last\n",
        Some("Changed first\nMiddle\nChanged last\n"),
    ),
    (
        "Changed first\nMiddle\nLast\n",
        "First\nChanged middle\nLast\n",
        None,
    ),
    (
        "Changed first\nMiddle\nLast\n",
        "Other first\nMiddle\nLast\n",
        None,
    ),
    (
        "Inserted\nFirst\nMiddle\nLast\n",
        "First\nMiddle\nChanged last",
        Some("Inserted\nFirst\nMiddle\nChanged last"),
    ),
    (
        "Middle\nLast\n",
        "First\nMiddle\nChanged last\n",
        Some("Middle\nChanged last\n"),
    ),
];

#[tokio::test]
async fn body_proposals_merge_separated_passages_and_refuse_overlapping_passages() {
    let (server, person) = setup().await;
    for (index, (current, proposed, merged)) in PASSAGE_MERGE_CASES.into_iter().enumerate() {
        let name = format!("Passages {index}");
        let entry = seed(&server, &person, &name).await;
        let key = entry["key"].as_str().unwrap();
        change_entry(
            &server,
            &person,
            key,
            json!({"content":"First\nMiddle\nLast\n"}),
        )
        .await;
        let initial = submit(
            &server,
            &person,
            json!({"action":"change","version":2,"target_key":key,"content":proposed}),
        )
        .await;
        change_entry(&server, &person, key, json!({"content":current})).await;
        let request_key = initial["key"].as_str().unwrap();
        let result = read(&server, &person, request_key).await;
        assert_eq!(result["proposals"][0]["outdated"], merged.is_none());
        if let Some(merged) = merged {
            assert_eq!(result["proposals"][0]["new_content"], merged);
            approve(&server, &person, request_key).await;
            assert_eq!(
                super::helpers::entry(&server, &person, key).await["content"],
                merged
            );
        } else {
            refuse_outdated(&server, &person, request_key).await;
            reject(&server, &person, request_key).await;
        }
    }
}

#[tokio::test]
async fn knowledge_writes_rebase_open_body_proposals() {
    let (server, person) = setup().await;
    for (index, operation) in ["move", "restore", "rule", "approval"]
        .into_iter()
        .enumerate()
    {
        let published = seed(&server, &person, &format!("Rebase {index}")).await;
        let key = published["key"].as_str().unwrap();
        if operation == "restore" {
            change_entry(&server, &person, key, json!({"summary":"Changed"})).await;
        }
        let current = entry(&server, &person, key).await;
        let proposed = submit(&server, &person, json!({"action":"change","version":current["version"],"target_key":key,"content":"Proposed"})).await;
        apply_rebase_write(&server, &person, key, operation).await;
        let request_key = proposed["key"].as_str().unwrap();
        let rebased = read(&server, &person, request_key).await;
        assert_eq!(rebased["proposals"][0]["outdated"], false);
        assert_eq!(
            rebased["proposals"][0]["base_version"],
            entry(&server, &person, key).await["version"]
        );
        if operation == "rule" {
            assert_eq!(
                rebased["proposals"][0]["hash"],
                proposed["proposals"][0]["hash"]
            );
        }
        approve(&server, &person, request_key).await;
        let result = entry(&server, &person, key).await;
        assert_eq!(result["content"], "Proposed");
        assert_eq!(
            result["summary"],
            if operation == "approval" {
                "Sibling summary"
            } else {
                "Summary"
            }
        );
    }
}

async fn apply_rebase_write(server: &Server, person: &Value, key: &str, operation: &str) {
    match operation {
        "move" => {
            change_entry(server, person, key, json!({"path":"Moved guide"})).await;
        }
        "restore" => {
            body(
                request(
                    server,
                    person,
                    Method::POST,
                    &format!("{}/{key}/restore", knowledge_path()),
                    json!({"from":1,"version":2}),
                )
                .await,
                StatusCode::OK,
            )
            .await;
        }
        "rule" => {
            let path = format!("{}/{key}", knowledge_path());
            mark(server, person, &path, true).await;
            mark(server, person, &path, false).await;
        }
        _ => {
            let sibling = submit(
                server,
                person,
                json!({"action":"change","version":1,"target_key":key,"summary":"Sibling summary"}),
            )
            .await;
            approve(server, person, sibling["key"].as_str().unwrap()).await;
        }
    }
}

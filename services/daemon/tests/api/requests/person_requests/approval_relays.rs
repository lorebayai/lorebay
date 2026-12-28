use super::arrivals::connect_shared_agent;
use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, assert_problem, authorize_for, call, call_error,
    create_password_session_ok, create_space, list_page, login, namespace_path, request,
    two_people,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::{iter::once, time::Duration};
use tokio::time::{sleep, timeout};

use crate::tasks::helpers as tasks;

const WORDS: &str = "Please approve this change exactly as proposed.";

async fn setup_approval() -> (Server, Value, Value, Value, Value) {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let guide = seed(&server, &sam, "Harbor guide").await;
    let pending = submit(
        &server,
        &harbor,
        with_task(
            json!({"action":"change","target_key":guide["key"],
        "version":1,"content":"Approved content","rationale":"Improve the guide"}),
            &task,
        ),
    )
    .await;
    (server, sam, juno, harbor, pending)
}

fn approval_arguments(server: &Server, pending: &Value) -> Value {
    json!({"space_id":server.space_id(),"proposal_id":pending["proposals"][0]["id"],
        "hash":pending["proposals"][0]["hash"],"quote":WORDS})
}

async fn web_approval(server: &Server, caller: &Value, pending: &Value) -> Value {
    let path = format!(
        "{}/approve",
        proposal_path(server, pending["proposals"][0]["id"].as_str().unwrap()).await
    );
    body(
        request(
            server,
            caller,
            Method::POST,
            &path,
            json!({"hash":pending["proposals"][0]["hash"],"quote":WORDS}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

async fn take_back(
    server: &Server,
    caller: &Value,
    pending: &Value,
    input: Value,
) -> reqwest::Response {
    let path = format!(
        "{}/{}/not-me",
        knowledge_path(),
        pending["target"]["key"].as_str().unwrap()
    );
    request(server, caller, Method::POST, &path, input).await
}

#[tokio::test]
async fn approve_knowledge_records_sams_approval_when_juno_relays_his_words() {
    let (server, sam, juno, _harbor, pending) = setup_approval().await;
    let answer = call(
        &server,
        &juno,
        "approve_knowledge",
        approval_arguments(&server, &pending),
    )
    .await;
    assert_eq!(answer["status"], "resolved");
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(current["resolution"]["by"]["name"], "alice");
    assert_eq!(
        current["resolution"]["channel"],
        "in chat, relayed by alice's Juno (Claude)"
    );
    let relay = &current["resolution"]["relay"];
    assert!(relay["agent"]["id"].is_string());
    assert_eq!(relay["agent"]["name"], "Juno");
    assert!(relay["sponsor"]["id"].is_string());
    assert_eq!(relay["sponsor"]["name"], "alice");
    assert_eq!(
        relay["vendor"],
        json!({"code":"claude","name":"Claude","strength":"declared"})
    );
    assert!(relay["sign_in"]["id"].is_string());
    assert_eq!(
        relay["sign_in"]["tool"],
        json!({"name":"Juno","version":null})
    );
    assert_eq!(relay["quote"], WORDS);
    let not_me = &current["resolution"]["not_me"];
    assert_eq!(not_me["state"], "available");
    assert_eq!(not_me["operation"], "not_me_knowledge");
    assert_eq!(not_me["version"], 2);
    assert_eq!(
        not_me["entry"],
        json!({"id":pending["target"]["id"],"key":pending["target"]["key"],"short_link":pending["target"]["short_link"]})
    );
    for key in ["request", "decision", "mode"] {
        assert!(not_me.get(key).is_none());
    }
    let applied = entry(&server, &sam, pending["target"]["key"].as_str().unwrap()).await;
    assert_eq!(applied["version"], 2);
    assert_eq!(
        applied["provenance"]["channel"],
        "in chat, relayed by alice's Juno (Claude)"
    );
    for shown in [&current["resolution"], &applied["provenance"]] {
        assert_eq!(shown["channel_code"], "chat_relay");
        let values = json!({"agent":"alice's Juno","vendor":"Claude"});
        assert_eq!(shown["channel_values"], values);
    }
}

#[tokio::test]
async fn approve_knowledge_takes_relay_through_web_api() {
    let (server, sam, juno, _harbor, pending) = setup_approval().await;
    let current = web_approval(&server, &juno, &pending).await;
    assert_eq!(
        current["resolution"]["channel"],
        "relayed by alice's Juno (Claude)"
    );
    assert_eq!(current["resolution"]["channel_code"], "cli_relay");
    let values = json!({"agent":"alice's Juno","vendor":"Claude"});
    assert_eq!(current["resolution"]["channel_values"], values);
    let own = submit(&server, &sam, creation("Own guide")).await;
    let own = approve(&server, &sam, own["id"].as_str().unwrap()).await;
    assert!(own["resolution"]["relay"].is_null());
    assert!(own["resolution"]["not_me"].is_null());
}

#[tokio::test]
async fn not_me_knowledge_restores_previous_version_and_reopens_proposal() {
    let (server, sam, juno, harbor, pending) = setup_approval().await;
    web_approval(&server, &juno, &pending).await;
    let preview = take_back(&server, &sam, &pending, json!({"version":2})).await;
    let status = preview.status();
    let preview: Value = preview.json().await.unwrap();
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{preview}");
    assert_eq!(preview["code"], "validation.failed");
    assert_eq!(
        preview["preview"],
        json!(["Restores v1 of Harbor guide and reopens bob's Harbor's change"])
    );
    let key = pending["target"]["key"].as_str().unwrap();
    assert_eq!(entry(&server, &sam, key).await["version"], 2);
    let result = body(
        take_back(&server, &sam, &pending, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["version"], 3);
    assert_eq!(result["entry"]["content"], "Content");
    assert_eq!(result["request"]["state"], "open");
    assert_eq!(result["request"]["waits_on"]["name"], "alice");
    assert_eq!(result["request"]["proposals"][0]["status"], "pending");
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let path = format!(
        "{}/approve",
        proposal_path(&server, current["proposals"][0]["id"].as_str().unwrap()).await
    );
    body(
        web_post(
            &server,
            &web,
            &path,
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(entry(&server, &sam, key).await["version"], 4);
    assert_relayed_move_restores_path(&server, &sam, &juno, &harbor, &pending).await;
}

#[tokio::test]
async fn get_knowledge_hides_channel_from_agent_that_posts_to_others() {
    let (server, sam, _, _, pending) = setup_approval().await;
    approve(&server, &sam, pending["id"].as_str().unwrap()).await;
    let person = entry(&server, &sam, pending["target"]["key"].as_str().unwrap()).await;
    assert!(person["provenance"]["channel"].is_string());
    let shared = connect_shared_agent(&server, &sam).await;
    let arguments = json!({"entry_id":pending["target"]["id"]});
    let read = call(&server, &shared, "get_knowledge", arguments).await;
    assert_eq!(read["provenance"]["approved_by"]["name"], "alice");
    assert_eq!(read["provenance"]["channel"], Value::Null);
    assert_eq!(read["provenance"]["channel_code"], Value::Null);
    assert_eq!(read["provenance"]["channel_values"], json!({}));
}

async fn assert_pending_approval(server: &Server, sam: &Value, pending: &Value) {
    assert_eq!(
        read(server, sam, pending["id"].as_str().unwrap()).await["proposals"][0]["status"],
        "pending"
    );
    assert_eq!(
        entry(server, sam, pending["target"]["key"].as_str().unwrap()).await["version"],
        1
    );
}

#[tokio::test]
async fn approve_knowledge_tells_viewer_agent_who_can_change_role() {
    let (server, owner, _) = tasks::setup().await;
    tasks::space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob helper").await;
    let pending = submit(&server, &owner, creation("Release guide")).await;
    tasks::space_member(&server, &owner, Method::PATCH, "viewer").await;
    let error = call_error(
        &server,
        &agent,
        "approve_knowledge",
        approval_arguments(&server, &pending),
    )
    .await;
    assert_eq!(error["code"], "access.role_not_allowed");
    let detail = error["detail"].as_str().unwrap();
    for expected in ["Viewer", "Team", "Owner", "Admin"] {
        assert!(detail.contains(expected), "{detail}");
    }
    server.stop().await;
}

#[tokio::test]
async fn approve_knowledge_records_nothing_when_relay_is_refused() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    let mut args = approval_arguments(&server, &pending);
    args.as_object_mut().unwrap().remove("quote");
    let error = call_error(&server, &juno, "approve_knowledge", args).await;
    assert_eq!(error["code"], "validation.failed");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("A relay needs alice's own words, quoted")
    );
    assert_pending_approval(&server, &sam, &pending).await;
    let rule = submit(
        &server,
        &sam,
        json!({"action":"change","target_key":pending["target"]["key"],"version":1,"rule":true}),
    )
    .await;
    let error = call_error(
        &server,
        &juno,
        "approve_knowledge",
        approval_arguments(&server, &rule),
    )
    .await;
    assert_eq!(error["code"], "request.relay_not_allowed");
    let detail = error["detail"].as_str().unwrap();
    assert!(
        detail.contains(rule["short_link"].as_str().unwrap()),
        "{detail}"
    );
    assert_pending_approval(&server, &sam, &rule).await;
    let kit = authorize_for(&server, &sam, "Kit").await;
    let task = tasks::create(&server, &kit, "team", "Kit's proposal").await;
    let own = submit(&server, &kit, with_task(json!({"action":"change","target_key":pending["target"]["key"],"version":1,"summary":"Kit's edit","rationale":"Improve guide"}), &task)).await;
    let error = call_error(
        &server,
        &kit,
        "approve_knowledge",
        approval_arguments(&server, &own),
    )
    .await;
    assert_eq!(error["code"], "request.relay_not_allowed");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("Kit raised it, so alice approves it at")
    );
    assert_pending_approval(&server, &sam, &own).await;
    assert_removed_delete_relay_refused(&server, &sam, &juno).await;
}

#[tokio::test]
async fn knowledge_history_gives_not_me_only_to_sam() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    web_approval(&server, &juno, &pending).await;
    let key = pending["target"]["key"].as_str().unwrap();
    assert_eq!(
        versions(&server, &sam, key).await[0]["not_me"]["state"],
        "available"
    );
    let dana = login(&server, "bob").await;
    assert!(versions(&server, &dana, key).await[0]["not_me"].is_null());
    assert!(versions(&server, &juno, key).await[0]["not_me"].is_null());
    body(
        take_back(&server, &sam, &pending, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    let history = versions(&server, &sam, key).await;
    assert_eq!(history[1]["not_me"]["state"], "voided");
    assert_eq!(history[1]["not_me"]["voided_by"]["name"], "alice");
    assert!(history[1]["provenance"]["approved_by"].is_null());
    assert_eq!(history[1]["taken_back"]["version"], 2);
    assert_eq!(history[1]["taken_back"]["by"]["name"], "alice");
    assert_eq!(history[0]["taken_back"]["version"], 2);
    assert_eq!(history[0]["taken_back"]["by"]["name"], "alice");
}

async fn approved_create_batch(
    server: &Server,
    sam: &Value,
    juno: &Value,
    harbor: &Value,
) -> Value {
    let task = tasks::create(server, harbor, "team", "Create two guides").await;
    let response = request(server, harbor, Method::POST, &submit_path(), json!({"task_id":task["task_id"],"proposals":[
        {"action":"create","path":"Guide A","summary":"A","content":"Body A","rationale":"Guide A"},
        {"action":"create","path":"Guide B","summary":"B","content":"Body B","rationale":"Guide B"}]})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response: Value = response.json().await.unwrap();
    let pending = response["requests"][0].clone();
    for proposal in pending["proposals"].as_array().unwrap() {
        let current = json!({"proposals":[proposal]});
        web_approval(server, juno, &current).await;
    }
    read(server, sam, pending["id"].as_str().unwrap()).await
}

fn proposal_target(pending: &Value, index: usize) -> Value {
    json!({"target":pending["proposals"][index]["target"],"id":pending["id"]})
}

#[tokio::test]
async fn not_me_knowledge_removes_entry_created_by_relayed_approval() {
    let (server, sam, juno, harbor, _) = setup_approval().await;
    let pending = approved_create_batch(&server, &sam, &juno, &harbor).await;
    let a = proposal_target(&pending, 0);
    let b = proposal_target(&pending, 1);
    let key_a = a["target"]["key"].as_str().unwrap();
    let key_b = b["target"]["key"].as_str().unwrap();
    assert_eq!(entry(&server, &sam, key_a).await["version"], 1);
    assert_eq!(entry(&server, &sam, key_b).await["version"], 1);
    let result = body(
        take_back(&server, &sam, &a, json!({"version":1,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["kind"], "deletion");
    assert_eq!(result["entry"]["version"], 2);
    assert_eq!(
        versions(&server, &sam, key_a).await[0]["taken_back"]["version"],
        1
    );
    assert_eq!(
        versions(&server, &sam, key_b).await[0]["not_me"]["state"],
        "available"
    );
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let proposal = current["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["target"]["key"] == key_a)
        .unwrap();
    let path = format!(
        "{}/approve",
        proposal_path(&server, proposal["id"].as_str().unwrap()).await
    );
    let web = create_password_session_ok(&server, DEVICE_A).await;
    body(
        web_post(&server, &web, &path, json!({"hash":proposal["hash"]})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(entry(&server, &sam, key_a).await["version"], 3);
    assert_eq!(entry(&server, &sam, key_a).await["kind"], "content");
}

async fn reopened_create(server: &Server, sam: &Value, juno: &Value) -> Value {
    let pending = submit(server, sam, creation("Reopened create")).await;
    web_approval(server, juno, &pending).await;
    body(
        take_back(server, sam, &pending, json!({"version":1,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    read(server, sam, pending["id"].as_str().unwrap()).await
}

#[tokio::test]
async fn not_me_request_keeps_reopened_create_removed() {
    let (server, sam, juno, harbor, _) = setup_approval().await;
    let dana = login(&server, "bob").await;
    let pending = reopened_create(&server, &sam, &juno).await;
    let args = approval_arguments(&server, &pending);
    call(&server, &harbor, "decline_knowledge", args).await;
    let declined = read(&server, &dana, pending["id"].as_str().unwrap()).await;
    let path = format!("{}/not-me", by_key(pending["id"].as_str().unwrap()));
    let reopened = body(
        request(
            &server,
            &dana,
            Method::POST,
            &path,
            json!({"decision":declined["resolution"]["not_me"]["decision"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reopened["proposals"][0]["status"], "pending");
    let key = pending["target"]["key"].as_str().unwrap();
    assert_eq!(entry(&server, &sam, key).await["kind"], "deletion");
    assert_eq!(versions(&server, &sam, key).await[0]["version"], 2);
    let removed = call(
        &server,
        &juno,
        "get_knowledge",
        json!({"entry_id":pending["target"]["id"]}),
    )
    .await;
    assert_eq!(removed["state"], "removed");
    assert!(removed["removed"]["by"]["id"].is_string());
    assert!(removed["removed"]["at"].is_string());
    assert!(removed["content"].is_null() && removed["summary"].is_null());
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let path = format!(
        "{}/approve",
        proposal_path(&server, current["proposals"][0]["id"].as_str().unwrap()).await
    );
    body(
        web_post(
            &server,
            &web,
            &path,
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(entry(&server, &sam, key).await["version"], 3);
}

async fn reversal(server: &Server, sam: &Value, juno: &Value, pending: &Value) -> Value {
    web_approval(server, juno, pending).await;
    change_entry(
        server,
        sam,
        pending["target"]["key"].as_str().unwrap(),
        json!({"version":2,"summary":"A later summary"}),
    )
    .await;
    body(
        take_back(server, sam, pending, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn not_me_knowledge_opens_reversing_proposal_when_later_version_followed() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    web_approval(&server, &juno, &pending).await;
    change_entry(
        &server,
        &sam,
        pending["target"]["key"].as_str().unwrap(),
        json!({"version":2,"summary":"A later summary"}),
    )
    .await;
    let preview = assert_problem(
        take_back(&server, &sam, &pending, json!({"version":2})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        preview["preview"],
        json!(["Keeps v3 of Harbor guide and opens a Proposal reversing v2's change"])
    );
    let result = body(
        take_back(&server, &sam, &pending, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["version"], 3);
    assert_reversing_request(&result["request"]);
    assert_lorebay_proposer(&server, &sam, &result["request"]).await;
    let original = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(original["state"], "resolved");
    assert_eq!(original["resolution"]["not_me"]["state"], "voided");
    let bob = login(&server, "bob").await;
    let original = read(&server, &bob, pending["id"].as_str().unwrap()).await;
    assert!(original["resolution"]["not_me"].is_null());
    assert_eq!(original["proposals"][0]["taken_back_by"], "alice");
    assert!(
        original["resolution"]["outcome"]
            .as_str()
            .unwrap()
            .contains("taken back by alice")
    );
}

#[tokio::test]
async fn not_me_knowledge_returns_preview_changed_when_later_version_arrives() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    web_approval(&server, &juno, &pending).await;
    let first = assert_problem(
        take_back(&server, &sam, &pending, json!({"version":2})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    change_entry(
        &server,
        &sam,
        pending["target"]["key"].as_str().unwrap(),
        json!({"version":2,"summary":"A later summary"}),
    )
    .await;
    let changed = assert_problem(
        take_back(
            &server,
            &sam,
            &pending,
            json!({"version":2,"confirm":true,"preview":first["preview"]}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.preview_changed",
    )
    .await;
    assert_eq!(
        changed["preview"],
        json!(["Keeps v3 of Harbor guide and opens a Proposal reversing v2's change"])
    );
    let original = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(original["resolution"]["not_me"]["state"], "available");
    let result = body(
        take_back(
            &server,
            &sam,
            &pending,
            json!({"version":2,"confirm":true,"preview":changed["preview"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["version"], 3);
    assert_reversing_request(&result["request"]);
}

fn assert_reversing_request(request: &Value) {
    assert_eq!(request["waits_on"]["name"], "alice");
    assert_eq!(
        request["words"]["note"],
        "v2's change was taken back by alice (Not me); review it."
    );
    let decisions: Vec<_> = request["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["operation"].clone())
        .collect();
    assert_eq!(
        decisions,
        vec![json!("approve_knowledge"), json!("dismiss_knowledge")]
    );
    let dismiss = &request["decisions"][1]["bound"];
    assert!(dismiss["proposal"].is_string());
    assert!(dismiss.get("hash").is_none());
}

#[tokio::test]
async fn reversing_proposal_refuses_decline_withdraw_and_settles_by_dismissal() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    let result = reversal(&server, &sam, &juno, &pending).await;
    let reversing = &result["request"];
    let decline = format!(
        "{}/decline",
        proposal_path(&server, reversing["proposals"][0]["id"].as_str().unwrap()).await
    );
    assert_problem(
        request(
            &server,
            &sam,
            Method::POST,
            &decline,
            json!({"hash":reversing["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_reversing_refusals(&server, &sam, &juno, reversing).await;
    let dana = login(&server, "bob").await;
    let dismiss = format!(
        "{}/dismiss",
        proposal_path(&server, reversing["proposals"][0]["id"].as_str().unwrap()).await
    );
    let settled = body(
        request(&server, &dana, Method::POST, &dismiss, json!({})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(settled["state"], "resolved");
    assert_eq!(settled["proposals"][0]["status"], "dismissed");
    assert_eq!(
        entry(&server, &sam, pending["target"]["key"].as_str().unwrap()).await["version"],
        3
    );
    let own = submit(&server, &sam, creation("Ordinary guide")).await;
    let dismiss = format!(
        "{}/dismiss",
        proposal_path(&server, own["proposals"][0]["id"].as_str().unwrap()).await
    );
    assert_problem(
        request(&server, &sam, Method::POST, &dismiss, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

async fn assert_reversing_refusals(server: &Server, sam: &Value, juno: &Value, reversing: &Value) {
    for (action, input) in [
        ("withdraw", json!({})),
        (
            "revisions",
            json!({"proposal_id":reversing["proposals"][0]["id"],"summary":"Revised summary"}),
        ),
    ] {
        let path = format!("{}/{action}", by_key(reversing["id"].as_str().unwrap()));
        assert_problem(
            request(server, sam, Method::POST, &path, input).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
    let path = format!(
        "{}/dismiss",
        proposal_path(server, reversing["proposals"][0]["id"].as_str().unwrap()).await
    );
    assert_problem(
        request(server, juno, Method::POST, &path, json!({})).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
}

async fn pending_change_batch(server: &Server, sam: &Value, harbor: &Value) -> Value {
    let first = seed(server, sam, "Withdrawal first").await;
    let second = seed(server, sam, "Withdrawal second").await;
    let task = tasks::create(server, harbor, "team", "Two changes").await;
    let response = request(server, harbor, Method::POST, &submit_path(), json!({"task_id":task["task_id"],"proposals":[
        {"action":"change","target_key":first["key"],"version":1,"content":"New first","rationale":"Improve first"},
        {"action":"change","target_key":second["key"],"version":1,"content":"New second","rationale":"Improve second"}]})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response: Value = response.json().await.unwrap();
    response["requests"][0].clone()
}

#[tokio::test]
async fn not_me_knowledge_on_withdrawn_request_opens_reversing_proposal() {
    let (server, sam, juno, harbor, _) = setup_approval().await;
    let pending = pending_change_batch(&server, &sam, &harbor).await;
    web_approval(
        &server,
        &juno,
        &json!({"proposals":[pending["proposals"][0]]}),
    )
    .await;
    let path = format!("{}/withdraw", by_key(pending["id"].as_str().unwrap()));
    body(
        request(&server, &harbor, Method::POST, &path, json!({})).await,
        StatusCode::OK,
    )
    .await;
    let target = proposal_target(&pending, 0);
    let preview = assert_problem(
        take_back(&server, &sam, &target, json!({"version":2})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(
        preview["preview"][0]
            .as_str()
            .unwrap()
            .contains("was withdrawn")
    );
    let result = body(
        take_back(&server, &sam, &target, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["version"], 2);
    assert_eq!(result["request"]["waits_on"]["name"], "alice");
    assert_ne!(result["request"]["id"], pending["id"]);
    assert_eq!(
        read(&server, &sam, pending["id"].as_str().unwrap()).await["state"],
        "withdrawn"
    );
}

#[tokio::test]
async fn not_me_knowledge_answers_documented_refusals() {
    let (server, sam, juno, _, pending) = setup_approval().await;
    assert_own_approval_refused(&server, &sam).await;
    let dana = login(&server, "bob").await;
    let dana_relay = authorize_for(&server, &dana, "Dana relay").await;
    let other = submit(&server, &sam, creation("Dana approval")).await;
    web_approval(&server, &dana_relay, &other).await;
    assert_problem(
        take_back(&server, &sam, &other, json!({"version":1,"confirm":true})).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    web_approval(&server, &juno, &pending).await;
    assert_problem(
        take_back(
            &server,
            &sam,
            &pending,
            json!({"version":2,"quote":"Take it back","confirm":true}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let args = json!({"space_id":server.space_id(),"entry_id":pending["target"]["id"],"version":2});
    let preview = call_error(&server, &juno, "not_me_knowledge", args.clone()).await;
    assert_eq!(preview["code"], "validation.failed");
    assert!(preview["preview"].is_array());
    assert_eq!(
        entry(&server, &sam, pending["target"]["key"].as_str().unwrap()).await["version"],
        2
    );
    let mut confirmed = args;
    confirmed["confirm"] = json!(true);
    let missing = call_error(&server, &juno, "not_me_knowledge", confirmed.clone()).await;
    assert_eq!(missing["code"], "validation.failed");
    assert!(
        missing["detail"]
            .as_str()
            .unwrap()
            .contains("own words, quoted")
    );
    confirmed["quote"] = json!("That was not my approval.");
    assert_eq!(
        call(&server, &juno, "not_me_knowledge", confirmed).await["entry"]["version"],
        3
    );
    assert_problem(
        take_back(&server, &sam, &pending, json!({"version":2,"confirm":true})).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn not_me_knowledge_restores_entry_removed_by_relayed_approval() {
    let (server, sam, juno, harbor, pending) = setup_approval().await;
    let task = tasks::create(&server, &harbor, "team", "Remove guide").await;
    let removal = submit(&server, &harbor, with_task(json!({"action":"delete","target_key":pending["target"]["key"],"version":1,"rationale":"No longer needed"}), &task)).await;
    web_approval(&server, &juno, &removal).await;
    let result = body(
        take_back(
            &server,
            &juno,
            &removal,
            json!({"version":2,"confirm":true,"quote":"That was not my approval."}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["version"], 3);
    assert_eq!(result["entry"]["content"], "Content");
    assert_eq!(result["entry"]["kind"], "content");
    assert_eq!(result["request"]["proposals"][0]["status"], "pending");
    assert_eq!(
        versions(&server, &sam, removal["target"]["key"].as_str().unwrap()).await[0]["taken_back"]
            ["version"],
        2
    );
    let key = removal["target"]["key"].as_str().unwrap();
    let withdrawn = entry(&server, &sam, &format!("{key}?r=2")).await;
    assert_eq!(withdrawn["kind"], "deletion");
    assert!(withdrawn["provenance"]["approved_by"].is_null());
    assert!(withdrawn["provenance"]["channel"].is_null());
    assert_eq!(withdrawn["provenance"]["removed_by"]["name"], "alice");
}

/// Harbor's change, approved by Juno with Sam's words, with Harbor listening.
async fn approved_change(server: &Server) -> (Value, Value, Value, Value) {
    let sam = server.tokens().await;
    create_space(server, &sam, "Team").await;
    let harbor = authorize_for(server, &sam, "Harbor").await;
    let juno = authorize_claude_agent(server, &sam, "Juno").await;
    call(
        server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h"}),
    )
    .await;
    let guide = seed(server, &sam, "Historical guide").await;
    let pending = submit(server, &harbor, json!({"action":"change","target_key":guide["key"],"version":1,"content":"New content","rationale":"Improve guide"})).await;
    web_approval(server, &juno, &pending).await;
    (sam, juno, harbor, pending)
}

async fn historical_approval(server: &Server) -> (Value, Value, Value) {
    let (sam, _, harbor, pending) = approved_change(server).await;
    body(
        take_back(server, &sam, &pending, json!({"version":2,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    let current = read(server, &sam, pending["id"].as_str().unwrap()).await;
    let path = format!(
        "{}/decline",
        proposal_path(server, pending["proposals"][0]["id"].as_str().unwrap()).await
    );
    let web = create_password_session_ok(server, DEVICE_A).await;
    body(
        web_post(
            server,
            &web,
            &path,
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    (sam, harbor, pending)
}

#[tokio::test]
async fn asking_agent_hears_original_approval_after_not_me_knowledge() {
    let server = two_people().await;
    let (_, harbor, pending) = historical_approval(&server).await;
    let arrivals = call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h"}),
    )
    .await;
    let items = arrivals["items"].as_array().unwrap();
    let answers: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item["kind"] == "answer" && item["key"] == pending["key"])
        .collect();
    assert_eq!(answers.len(), 2, "{arrivals}");
    let taken_back = items
        .iter()
        .position(|item| item["kind"] == "not_me")
        .unwrap();
    assert!(answers[0].0 < taken_back, "{arrivals}");
    let taken_back = &items[taken_back];
    let key = pending["key"].as_str().unwrap();
    let address = taken_back["address"].as_str().unwrap();
    assert!(
        address.ends_with(&format!("/requests/{key}")),
        "{taken_back}"
    );
    assert_eq!(
        taken_back["words"],
        format!("{key}'s approval was taken back by alice (Not me) · open in Lorebay: {address}")
    );
    assert!(
        answers[0].1["words"]
            .as_str()
            .unwrap()
            .contains(" approved by alice at "),
        "{arrivals}"
    );
    assert!(
        answers[1].1["words"]
            .as_str()
            .unwrap()
            .contains(" declined by alice at "),
        "{arrivals}"
    );
}

#[tokio::test]
async fn asking_agent_hears_that_a_followed_approval_was_taken_back() {
    let server = two_people().await;
    let (sam, _, harbor, pending) = approved_change(&server).await;
    let guide = pending["target"]["key"].as_str().unwrap();
    change_entry(&server, &sam, guide, json!({"summary":"Later summary"})).await;
    let input = json!({"version":2,"confirm":true});
    body(
        take_back(&server, &sam, &pending, input).await,
        StatusCode::OK,
    )
    .await;
    let session = json!({"session_id":"sess-h"});
    let arrivals = call(&server, &harbor, "list_arrivals", session).await;
    let items = arrivals["items"].as_array().unwrap();
    let answer = items
        .iter()
        .position(|item| item["kind"] == "answer" && item["key"] == pending["key"])
        .unwrap();
    let taken_back = items
        .iter()
        .position(|item| item["kind"] == "not_me")
        .unwrap();
    assert!(answer < taken_back, "{arrivals}");
    let taken_back = &items[taken_back];
    let key = pending["key"].as_str().unwrap();
    let address = taken_back["address"].as_str().unwrap();
    assert!(
        address.ends_with(&format!("/requests/{key}")),
        "{taken_back}"
    );
    let words =
        format!("{key}'s approval was taken back by alice (Not me) · open in Lorebay: {address}");
    assert_eq!(taken_back["words"], words);
    assert_eq!(taken_back["request_id"], pending["id"]);
}

#[tokio::test]
async fn feed_answer_lines_keep_approval_after_not_me_knowledge() {
    let server = Server::configured(|s| s["release"]["activity"] = json!(true)).await;
    let (sam, _, pending) = historical_approval(&server).await;
    let answers = timeout(Duration::from_secs(10), async {
        loop {
            let feed = list_page(
                &server,
                &sam,
                &namespace_path("/feed"),
                &[("space", "team")],
            )
            .await;
            let answers: Vec<_> = feed["items"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|card| card["lines"].as_array().unwrap())
                .flat_map(|line| once(line).chain(line["folded"].as_array().into_iter().flatten()))
                .filter(|line| {
                    line["kind"] == "answer" && line["records"][0]["id"] == pending["id"]
                })
                .map(|line| line["text"].clone())
                .collect();
            if answers.len() == 2 {
                break answers;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        answers,
        vec![
            json!("Declined Historical guide"),
            json!("Approved Historical guide, relayed by Juno · taken back by alice (Not me)"),
        ]
    );
    let knowledge = list_page(
        &server,
        &sam,
        &namespace_path("/feed"),
        &[("space", "team"), ("kind", "knowledge")],
    )
    .await;
    let approval = knowledge["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|card| card["lines"].as_array().unwrap())
        .flat_map(|line| once(line).chain(line["folded"].as_array().into_iter().flatten()))
        .find(|line| line["counts"]["knowledge_approved"] == 1)
        .expect("approval should remain in Knowledge activity");
    assert_eq!(
        approval["text"],
        "Approved Historical guide, relayed by Juno · taken back by alice (Not me)"
    );
}

async fn assert_relayed_move_restores_path(
    server: &Server,
    sam: &Value,
    juno: &Value,
    harbor: &Value,
    pending: &Value,
) {
    let task = tasks::create(server, harbor, "team", "Move guide").await;
    let moved = submit(server, harbor, with_task(json!({"action":"change","version":4,"target_key":pending["target"]["key"],"path":"Moved guide","rationale":"Move the guide"}), &task)).await;
    web_approval(server, juno, &moved).await;
    let key = moved["target"]["key"].as_str().unwrap();
    let current = entry(server, sam, key).await;
    assert_eq!(current["path"], "Moved guide");
    assert_eq!(current["version"], 5);
    let result = body(
        take_back(server, sam, &moved, json!({"version":5,"confirm":true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["entry"]["path"], "Harbor guide");
    assert_eq!(result["entry"]["version"], 6);
}

async fn assert_lorebay_proposer(server: &Server, sam: &Value, request: &Value) {
    let page = list_page(
        server,
        sam,
        &format!("{}/proposals", knowledge_path()),
        &[("batch", request["key"].as_str().unwrap())],
    )
    .await;
    let proposal = &page["items"][0]["proposals"][0];
    assert_eq!(proposal["proposed_by"]["kind"], "lorebay");
    assert_eq!(proposal["proposed_by"]["for"]["name"], "alice");
    assert!(proposal["rationale"].is_null());
}

async fn assert_own_approval_refused(server: &Server, sam: &Value) {
    let own = submit(server, sam, creation("Own approval")).await;
    approve(server, sam, own["id"].as_str().unwrap()).await;
    assert_problem(
        take_back(server, sam, &own, json!({"version":1,"confirm":true})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

async fn assert_removed_delete_relay_refused(server: &Server, sam: &Value, juno: &Value) {
    let guide = seed(server, sam, "Already removed guide").await;
    let key = guide["key"].as_str().unwrap();
    delete_entry(server, sam, key).await;
    let pending = submit(
        server,
        sam,
        json!({"action":"delete","target_key":key,"version":2}),
    )
    .await;
    let error = call_error(
        server,
        juno,
        "approve_knowledge",
        approval_arguments(server, &pending),
    )
    .await;
    assert_eq!(error["code"], "knowledge.proposal_stale");
    assert_eq!(
        read(server, sam, pending["id"].as_str().unwrap()).await["proposals"][0]["status"],
        "pending"
    );
    let current = entry(server, sam, key).await;
    assert_eq!(current["version"], 2);
    assert_eq!(current["kind"], "deletion");
    assert_eq!(
        versions(server, sam, key).await.as_array().unwrap().len(),
        2
    );
    assert_eq!(
        approve(server, sam, pending["id"].as_str().unwrap()).await["state"],
        "resolved"
    );
    assert_eq!(entry(server, sam, key).await["version"], 2);
}

async fn ask_approval(server: &Server, agent: &Value, to: &Value) -> Value {
    call(
        server,
        agent,
        "ask_approval",
        json!({"space_id":server.space_id(),"to":to,"action":"Deploy"}),
    )
    .await
}

#[tokio::test]
async fn approve_request_takes_browser_click_and_decline_request_records_relay() {
    let (server, sam, juno, harbor, _) = setup_team().await;
    let spaces = call(&server, &juno, "list_spaces", json!({})).await;
    let sam_id = &spaces["items"][0]["caller_person_id"];
    let ask = json!({"space_id":server.space_id(),"to":sam_id,"action":"Deploy","idempotency_key":uuid::Uuid::now_v7()});
    let asked = call(&server, &harbor, "ask_approval", ask.clone()).await;
    let id = asked["id"].as_str().unwrap();
    let link = format!("/team/team/requests/{}", asked["key"].as_str().unwrap());
    assert!(
        asked["address"].as_str().unwrap().ends_with(&link),
        "{asked}"
    );
    let repeated = call(&server, &harbor, "ask_approval", ask).await;
    assert!(
        !repeated["say"].as_str().unwrap().contains(&link),
        "{repeated}"
    );
    let path = format!("{}/approve", by_key(id));
    let quoted = json!({"quote":WORDS});
    let refused = assert_problem(
        request(&server, &juno, Method::POST, &path, quoted).await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    assert!(refused["detail"].as_str().unwrap().contains(&link));
    let read_by_asker = call(&server, &harbor, "get_request", json!({"request_id":id})).await;
    assert!(read_by_asker["say"].as_str().unwrap().contains(&link));
    let clicked = server.browser_post(TEST_USERNAME, &path, &json!({})).await;
    body(clicked, StatusCode::OK).await;
    let current = call(&server, &harbor, "get_request", json!({"request_id":id})).await;
    assert_eq!(current["resolution"]["by"]["name"], "alice");
    assert_eq!(current["resolution"]["outcome"], "Approved");
    assert!(current["say"].is_null());
    let own = ask_approval(&server, &juno, sam_id).await;
    call(
        &server,
        &juno,
        "decline_request",
        json!({"request_id":own["id"],"reason":"Not yet","quote":WORDS}),
    )
    .await;
    let current = read(&server, &sam, own["id"].as_str().unwrap()).await;
    assert_eq!(current["resolution"]["outcome"], "Not yet");
    assert_eq!(
        current["resolution"]["channel"],
        "in chat, relayed by Juno (Claude)"
    );
    assert_eq!(
        current["resolution"]["relay"]["attribution"],
        format!(
            "relayed by Juno, which raised {}",
            own["key"].as_str().unwrap()
        )
    );
}

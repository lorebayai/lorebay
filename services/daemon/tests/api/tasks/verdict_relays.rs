use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::accounts::personal_tokens;
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, assert_problem, authorize_for, call, call_error,
    create_password_session_ok, create_space, list_page, namespace_space_path, request, two_people,
};
use crate::idempotency;
use crate::live::events;
use crate::requests::person_requests::helpers::{body, read as read_request, requests_path};
use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;

use super::helpers::{read as read_task, space_member, tasks_path};
use super::results::{finish_for_verdict, post_verdict_ok};

const ACCEPT_WORDS: &str = "Accept the result, it covers everything.";

const VOID_WORDS: &str = "Take back that verdict, I did not approve it.";

async fn relay_setup() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "owner").await;
    let harbor = authorize_for(&server, &alice, "Harbor").await;
    let moss = authorize_claude_agent(&server, &alice, "Moss").await;
    (server, alice, harbor, moss)
}

async fn not_me_preview(server: &Server, caller: &Value, req_id: &str, decision: &Value) -> Value {
    let err = assert_problem(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/{req_id}/not-me", requests_path()),
            json!({"decision": decision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    err["preview"].clone()
}

async fn not_me_confirm(
    server: &Server,
    caller: &Value,
    req_id: &str,
    decision: &Value,
    preview: &Value,
) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/{req_id}/not-me", requests_path()),
            json!({"decision": decision, "confirm": true, "preview": preview}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

async fn void_over_api(server: &Server, caller: &Value, req_id: &str) -> (Value, Value) {
    let resolved = read_request(server, caller, req_id).await;
    let decision = resolved["resolution"]["not_me"]["decision"].clone();
    let preview = not_me_preview(server, caller, req_id, &decision).await;
    let updated = not_me_confirm(server, caller, req_id, &decision, &preview).await;
    (decision, updated)
}

async fn history_verdicts(server: &Server, caller: &Value, key: &str) -> Value {
    let with_results = list_page(
        server,
        caller,
        &format!("{}/{key}", tasks_path()),
        &[("include_results", "true")],
    )
    .await;
    with_results["results"]["items"].clone()
}

#[tokio::test]
async fn accept_relayed_over_web_api_once_with_idempotency() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &harbor, "Web relay accept", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    let (accepted, _) = idempotency::replay(
        &server,
        &moss,
        (Method::POST, &format!("{}/{key}/accept", tasks_path())),
        (json!({"version":1,"quote":ACCEPT_WORDS}), None),
        StatusCode::OK,
    )
    .await;
    assert_accept_projection(&server, &alice, key, req_id, &accepted).await;
    server.stop().await;
}

async fn assert_accept_projection(
    server: &Server,
    alice: &Value,
    key: &str,
    req_id: &str,
    accepted: &Value,
) {
    let expected_channel = "relayed by Moss (Claude)";
    assert_eq!(accepted["review"], "accepted");
    assert_eq!(accepted["verdict"]["by"]["name"], "alice");
    assert_eq!(accepted["verdict"]["channel"], expected_channel);
    assert_eq!(accepted["verdict"]["channel_code"], "cli_relay");
    let relayer = json!({"agent": "Moss", "vendor": "Claude"});
    assert_eq!(accepted["verdict"]["channel_values"], relayer);
    assert_eq!(accepted["verdict"]["relay"]["agent"]["name"], "Moss");
    assert_eq!(accepted["verdict"]["relay"]["sponsor"]["name"], "alice");
    assert_eq!(accepted["verdict"]["relay"]["quote"], ACCEPT_WORDS);
    assert!(accepted["verdict"]["relay"]["attribution"].is_null());

    let results = history_verdicts(server, alice, key).await;
    let verdicts = results[0]["verdicts"].as_array().unwrap();
    assert_eq!(verdicts.len(), 1);
    assert_eq!(verdicts[0]["channel_code"], "cli_relay");
    assert_eq!(verdicts[0]["channel_values"], relayer);
    assert_eq!(verdicts[0]["relay"]["agent"]["name"], "Moss");
    assert_eq!(verdicts[0]["relay"]["sign_in"]["tool"]["name"], "Moss");
    assert_eq!(verdicts[0]["relay"]["vendor"]["name"], "Claude");

    let resolved = read_request(server, alice, req_id).await;
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved["resolution"]["by"]["name"], "alice");
    assert_eq!(resolved["resolution"]["channel"], expected_channel);
    assert_eq!(resolved["resolution"]["relay"], verdicts[0]["relay"]);
    assert_eq!(resolved["resolution"]["not_me"]["state"], "available");
    assert_eq!(resolved["resolution"]["not_me"]["mode"], "preview");
}

#[tokio::test]
async fn personal_token_acceptance_names_the_person_and_token() {
    let (server, browser) = personal_tokens::fresh().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Worker").await;
    let task = finish_for_verdict(&server, &agent, "Token review", true, None).await;
    let created = personal_tokens::token(
        &server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await;
    let token = json!({"access_token":created["secret"]});
    let path = format!("{}/{}/accept", tasks_path(), task["key"].as_str().unwrap());
    let answer = body(
        request(&server, &token, Method::POST, &path, json!({"version":1})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        answer["verdict"]["channel"], "CLI, token release-bot",
        "{answer}"
    );
    assert_eq!(answer["verdict"]["channel_code"], "cli_token");
    assert_eq!(answer["verdict"]["by"]["name"], "alice");
    let audit = personal_tokens::audit_with(&server, &person, "release-bot").await;
    assert!(
        audit["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["actor"]["token"]["id"] == created["id"]
                && e["actor"]["person"]["name"] == "alice")
    );
    server.stop().await;
}

#[tokio::test]
async fn not_me_task_replays_receipt_for_relayed_acceptance() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let delivered =
        finish_for_verdict(&server, &harbor, "Delivered without review", false, None).await;
    let key = delivered["key"].as_str().unwrap();
    let path = format!("{}/{key}/not-me", tasks_path());
    let accepted = post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1, "quote":ACCEPT_WORDS}),
    )
    .await;
    let decision = &accepted["verdict"]["id"];

    let preview = task_take_back_preview(&server, &alice, &path, decision).await;
    let before = read_task(&server, &alice, key).await;
    assert_eq!(before["review"], "accepted");
    assert_eq!(before["verdicts"][0]["not_me"]["state"], "available");
    let (receipt, _) = idempotency::replay(
        &server,
        &alice,
        (Method::POST, &path),
        (
            json!({"decision":decision, "confirm":true, "preview":preview}),
            None,
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(receipt["task_id"], delivered["task_id"]);
    assert_eq!(receipt["decision"], *decision);
    assert_eq!(receipt["review"], "unreviewed");
    assert_eq!(receipt["review_revision"], 0);
    assert!(
        receipt["review_words"]
            .as_str()
            .unwrap()
            .starts_with("Delivered to ")
    );
    assert_eq!(receipt["verdicts"].as_array().unwrap().len(), 1);
    assert_eq!(receipt["verdicts"][0]["voided_by"]["name"], "alice");
    assert_eq!(receipt["verdicts"][0]["not_me"]["state"], "voided");
    let after = read_task(&server, &alice, key).await;
    assert!(after["review_request"].is_null());
    assert_acceptance_taken_back_once(&server, &harbor, key).await;
    server.stop().await;
}

async fn task_take_back_preview(
    server: &Server,
    caller: &Value,
    path: &str,
    decision: &Value,
) -> Value {
    let refusal = assert_problem(
        request(
            server,
            caller,
            Method::POST,
            path,
            json!({"decision":decision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    refusal["preview"].clone()
}

async fn assert_acceptance_taken_back_once(server: &Server, harbor: &Value, key: &str) {
    let response = call(server, harbor, "list_arrivals", json!({})).await;
    let words: Vec<_> = response["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "not_me" && item["key"] == key)
        .map(|item| item["words"].as_str().unwrap())
        .collect();
    assert_eq!(
        words,
        [format!(
            "The acceptance of {key}'s v1 was taken back by alice (Not me)."
        )]
    );
}

#[tokio::test]
async fn not_me_task_confirms_with_quote_over_mcp() {
    let (server, _alice, harbor, moss) = relay_setup().await;
    let delivered = finish_for_verdict(&server, &harbor, "Take back by agent", false, None).await;
    let key = delivered["key"].as_str().unwrap();
    let accepted = post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1, "quote":ACCEPT_WORDS}),
    )
    .await;
    let mut input = json!({"task_id":delivered["task_id"], "decision":accepted["verdict"]["id"]});
    let offered = call_error(&server, &moss, "not_me_task", input.clone()).await;
    assert_eq!(offered["code"], "validation.failed");
    input["confirm"] = json!(true);
    input["preview"] = offered["preview"].clone();
    let refused = call_error(&server, &moss, "not_me_task", input.clone()).await;
    assert_eq!(refused["code"], "validation.failed");
    input["quote"] = json!(VOID_WORDS);
    let receipt = call(&server, &moss, "not_me_task", input).await;
    assert_eq!(receipt["task_id"], delivered["task_id"]);
    assert_eq!(receipt["decision"], accepted["verdict"]["id"]);
    assert_eq!(receipt["review"], "unreviewed");
    assert_eq!(receipt["verdicts"][0]["voided_by"]["name"], "alice");
    assert!(receipt["verdicts"][0]["not_me"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn not_me_task_hints_reopened_result_to_personal_request_pages() -> anyhow::Result<()> {
    let (server, alice, harbor, moss) = relay_setup().await;
    let delivered = finish_for_verdict(&server, &harbor, "Watched result", true, None).await;
    let key = delivered["key"].as_str().unwrap();
    let request_id = delivered["review_request"]["id"].as_str().unwrap();
    let accepted = post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1, "quote":ACCEPT_WORDS}),
    )
    .await;
    let returned = post_verdict_ok(
        &server,
        &moss,
        key,
        "return",
        json!({"version":1, "review_revision":accepted["review_revision"], "reason":"Verify the result", "quote":"Please check it again."}),
    ).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let mut task_view = events(
        &server,
        &browser,
        &format!("{}/changes?live_view={key}", namespace_space_path("team")),
    )
    .await?;

    void_over_api(&server, &alice, request_id).await;
    task_view.hint("live_view", "tasks").await?;
    let mut requests = events(
        &server,
        &browser,
        &format!("/v1/namespaces/{TEST_USERNAME}/changes"),
    )
    .await?;
    let path = format!("{}/{key}/not-me", tasks_path());
    let decision = &returned["verdict"]["id"];
    let preview = task_take_back_preview(&server, &alice, &path, decision).await;
    body(
        request(
            &server,
            &alice,
            Method::POST,
            &path,
            json!({"decision":decision, "confirm":true, "preview":preview}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    task_view.hint("live_view", "tasks").await?;
    requests.hint("person", "requests").await?;
    assert_eq!(
        read_request(&server, &alice, request_id).await["state"],
        "open"
    );
    server.stop().await;
    Ok(())
}

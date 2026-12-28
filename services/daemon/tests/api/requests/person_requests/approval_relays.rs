use super::arrivals::connect_shared_agent;
use super::helpers::*;

use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, assert_problem, call, create_password_session_ok, list_page,
    login, request,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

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
        "in chat, relayed by Juno (Claude)"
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
        "in chat, relayed by Juno (Claude)"
    );
    for shown in [&current["resolution"], &applied["provenance"]] {
        assert_eq!(shown["channel_code"], "chat_relay");
        let values = json!({"agent":"Juno","vendor":"Claude"});
        assert_eq!(shown["channel_values"], values);
    }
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

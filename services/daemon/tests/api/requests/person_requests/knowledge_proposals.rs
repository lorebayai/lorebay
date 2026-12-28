use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use uuid::Uuid;

use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client, knowledge_key,
    list_page, login, named_agent_id, request, request_key,
};
use crate::idempotency;
use crate::tasks::helpers::create as create_task;

use super::helpers::{
    body, creation, entry, knowledge_path, proposal_path, read, revise, seed, setup, submit,
    with_task,
};

fn proposals_path() -> String {
    format!("{}/proposals", knowledge_path())
}

pub(crate) async fn authorize_claude_agent(server: &Server, owner: &Value, name: &str) -> Value {
    let client_id = server
        .register_client_with(json!({
            "client_name": name,
            "software_id": "claude-code",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    authorize_for_client(server, &client_id, owner).await.tokens
}

async fn submit_batch(server: &Server, caller: &Value, proposals: Vec<Value>) -> Value {
    let response = request(
        server,
        caller,
        Method::POST,
        &format!("{}/propose", knowledge_path()),
        json!({"proposals": proposals}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

fn assert_create_proposal_fields(group: &Value, review: &Value, agent_id: &str) {
    assert_eq!(group["kind"], "batch");
    assert_eq!(group["section"], "waiting_on_you");
    assert_eq!(group["title"], "1 Knowledge change from Harbor");
    assert_eq!(group["viewed_count"], "1 of 1 viewed");
    assert_eq!(group["request"]["key"], request_key(1));
    assert!(group["request"]["short_link"].is_string());
    assert_eq!(review["title"], "Deploy");
    assert_eq!(review["entry"]["key"], knowledge_key(2));
    assert_eq!(review["entry"]["path"], "guides/deploy.md");
    assert!(review["entry"]["short_link"].is_string());
    assert_eq!(review["proposed_by"]["kind"], "agent");
    assert_eq!(review["proposed_by"]["id"], agent_id);
    assert_eq!(review["proposed_by"]["name"], "Harbor");
    assert_eq!(review["proposed_by"]["vendor"]["code"], "claude");
    assert_eq!(review["proposed_by"]["vendor"]["name"], "Claude");
    assert_eq!(review["proposed_by"]["vendor"]["strength"], "declared");
    assert_eq!(review["proposed_by"]["for"]["name"], "alice");
    assert_eq!(review["rationale"], "Document deployment");
    assert_eq!(review["written_for"], Value::Null);
    assert_eq!(review["state"], "open");
    assert_eq!(review["out_of_date"], false);
    assert_eq!(review["rule_change"], false);
    assert_eq!(review["viewed"], true);
    assert!(review.get("similar").is_none());
    assert_eq!(review["placement"], "Joins Guides (1), before Zebra");
    assert_eq!(review["effects"], json!([]));
    assert_eq!(review["change"]["entry"]["path"], "guides/deploy.md");
    assert_eq!(review["change"]["entry"]["name"], "Deploy");
    assert_eq!(review["change"]["entry"]["summary"], "Deploy steps");
    assert_eq!(review["change"]["entry"]["body"], "Run deploy.");
    assert_eq!(review["change"]["entry"]["rule"], false);
    assert_eq!(review["change"]["entry"]["files"], json!([]));
    assert_eq!(review["change"]["folder"], json!(["Deploy", "Zebra"]));
    assert_eq!(
        review["change"]["difference"],
        json!([
            "Creates guides/deploy.md",
            "Name: Deploy",
            "Summary: Deploy steps",
            "{+Run deploy.+}"
        ])
    );
    assert_eq!(
        review["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["operation"].clone())
            .collect::<Vec<_>>(),
        vec![json!("approve_knowledge"), json!("decline_knowledge")]
    );
}

#[tokio::test]
async fn list_knowledge_proposals_returns_create_review() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "guides/zebra").await;
    let agent = authorize_claude_agent(&server, &owner, "Harbor").await;
    let agent_id = named_agent_id(&server, &agent).await;
    let task = create_task(&server, &agent, "team", "Draft guide").await;
    submit(
        &server,
        &agent,
        with_task(
            json!({
                "action": "create",
                "path": "guides/deploy.md",
                "name": "Deploy",
                "summary": "Deploy steps",
                "content": "Run deploy.",
                "rationale": "Document deployment"
            }),
            &task,
        ),
    )
    .await;
    let page = list_page(&server, &owner, &proposals_path(), &[]).await;
    assert_eq!(page["waits"]["total"], 1);
    assert!(page["waits"]["line"].as_str().unwrap().contains("today 1"));
    let group = &page["items"][0];
    let review = &group["proposals"][0];
    assert_create_proposal_fields(group, review, &agent_id);
    let own = read(&server, &owner, &request_key(1)).await;
    assert_eq!(group["request"]["short_link"], own["short_link"]);
    assert_expired_sign_in_keeps_vendor_code(&server, &owner).await;
}

async fn assert_expired_sign_in_keeps_vendor_code(server: &Server, owner: &Value) {
    server
        .expire_oauth_credential("agent_sign_in", "refresh_expires_at")
        .await;
    let after = list_page(server, owner, &proposals_path(), &[]).await;
    let vendor = &after["items"][0]["proposals"][0]["proposed_by"]["vendor"];
    assert_eq!(vendor, &json!({"code": "claude", "name": "Claude"}));
}

#[tokio::test]
async fn list_knowledge_proposals_returns_change_and_delete_reviews() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "guides/alpha").await;
    seed(&server, &owner, "guides/beta").await;
    submit_batch(
        &server,
        &owner,
        vec![
            json!({"action":"change","version":1,"target_key":knowledge_key(1),"content":"Updated alpha.","rule":true}),
            json!({"action":"delete","version":1,"target_key":knowledge_key(2)}),
        ],
    )
    .await;
    let page = list_page(&server, &owner, &proposals_path(), &[]).await;
    assert_eq!(page["items"][0]["section"], "waiting_on_you");
    assert_eq!(page["items"][0]["viewed_count"], "1 of 1 viewed");
    assert_change_review(&page["items"][0]["proposals"][0]);
    assert_delete_review(&page["items"][1]["proposals"][0]);
}

fn assert_change_review(review: &Value) {
    assert_eq!(review["proposed_by"]["kind"], "person");
    assert_eq!(review["written_for"], 1);
    assert_eq!(review["rule_change"], true);
    assert_eq!(review["placement"], "Updates Guides (2), before Beta");
    assert_eq!(
        review["effects"],
        json!(["every agent reads this at session start · Rules limit 0% → 1%"])
    );
    assert_eq!(
        review["change"]["difference"],
        json!(["Becomes a Rule", "[-Content-]{+Updated alpha.+}"])
    );
    assert_eq!(review["decisions"][0]["requires_step_up"], true);
    assert_eq!(review["decisions"][0]["channel_limit"], "step_up_page");
}

fn assert_delete_review(review: &Value) {
    assert_eq!(review["written_for"], 1);
    assert_eq!(review["placement"], "Removes from Guides (2)");
    assert_eq!(review["change"]["entry"], Value::Null);
    assert_eq!(
        review["change"]["difference"],
        json!(["Removes guides/beta", "[-Content-]"])
    );
    assert_eq!(review["change"]["folder"], json!(["Alpha"]));
}

#[tokio::test]
async fn list_knowledge_proposals_refuses_agent_and_outsider() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Reader").await;
    let outsider = login(&server, "bob").await;
    assert_problem(
        request(&server, &agent, Method::GET, &proposals_path(), Value::Null).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_problem(
        request(
            &server,
            &outsider,
            Method::GET,
            &proposals_path(),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn approve_knowledge_refuses_stale_hash_from_list_knowledge_proposals() {
    let (server, owner) = setup().await;
    submit(&server, &owner, creation("Guide")).await;
    let first = list_page(&server, &owner, &proposals_path(), &[]).await;
    let proposal = &first["items"][0]["proposals"][0];
    let stale_hash = proposal["change"]["hash"].as_str().unwrap();
    let proposal_id = proposal["id"].as_str().unwrap();
    revise(
        &server,
        &owner,
        &request_key(1),
        json!({"summary":"Revised"}),
    )
    .await;
    let approve_url = format!("{}/approve", proposal_path(&server, proposal_id).await);
    let key = Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            &server,
            &owner,
            (Method::POST, &approve_url, &key),
            json!({"hash": stale_hash}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.proposal_changed",
    )
    .await;
    let fresh = list_page(&server, &owner, &proposals_path(), &[]).await;
    let fresh_hash = fresh["items"][0]["proposals"][0]["change"]["hash"]
        .as_str()
        .unwrap();
    let approved = body(
        idempotency::send(
            &server,
            &owner,
            (Method::POST, &approve_url, &key),
            json!({"hash": fresh_hash}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(approved["status"], "resolved");
    assert_eq!(
        entry(&server, &owner, &knowledge_key(1)).await["summary"],
        "Revised"
    );
    assert_eq!(
        list_page(&server, &owner, &proposals_path(), &[]).await["items"],
        json!([])
    );
}

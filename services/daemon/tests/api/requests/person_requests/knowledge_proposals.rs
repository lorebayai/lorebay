use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::helpers::{
    REDIRECT_URI, Server, TEST_PASSWORD, assert_problem, authorize_for, authorize_for_client,
    create_space, knowledge_key, list_page, list_response, login, named_agent_id,
    namespace_space_path, request, request_key,
};
use crate::idempotency;
use crate::tasks::helpers::create as create_task;

use super::helpers::{
    batch, body, by_key, creation, entry, knowledge_path, proposal_path, read, revise, seed, setup,
    submit, submit_path, with_task,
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
    assert_eq!(review["entry"]["short_link"], Value::Null);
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
        review["effects"][0],
        "every agent reads this at session start · Rules limit 0% → 1%"
    );
    let unapprovable = review["effects"][1].as_str().unwrap();
    assert!(unapprovable.starts_with("Rule changes can't be approved here yet"));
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
async fn propose_and_revise_repeats_say_nobody_can_approve_rule_change() {
    let (server, owner) = setup().await;
    let guide = seed(&server, &owner, "guides/alpha").await;
    let change = json!({"action":"change","version":1,"target_key":guide["key"],"rule":true});
    let path = submit_path();
    let parent = repeat_says_unapprovable(&server, &owner, &path, batch(change)).await;
    let path = format!("{}/revisions", by_key(parent["key"].as_str().unwrap()));
    let revision = json!({"proposal_id":parent["proposals"][0]["id"],"summary":"Sharper"});
    repeat_says_unapprovable(&server, &owner, &path, revision).await;
    server.stop().await;
}

/// Sends one keyed write twice and returns the first answer.
async fn repeat_says_unapprovable(
    server: &Server,
    tokens: &Value,
    path: &str,
    input: Value,
) -> Value {
    let key = Uuid::now_v7().to_string();
    let call = (Method::POST, path, key.as_str());
    let first = idempotency::send(server, tokens, call.clone(), input.clone()).await;
    let first = body(first, StatusCode::CREATED).await;
    let again = idempotency::send(server, tokens, call, input).await;
    let again = body(again, StatusCode::CREATED).await;
    for answer in [&first, &again] {
        let say = answer["say"].as_str().unwrap_or_default();
        assert!(
            say.starts_with("Rule changes can't be approved here yet"),
            "{answer}"
        );
    }
    first
}

#[tokio::test]
async fn list_knowledge_proposals_groups_filters_and_paginates() {
    let (server, owner) = setup().await;
    submit(
        &server,
        &owner,
        json!({"action":"create","path":"guides/a.md","summary":"S","content":"A"}),
    )
    .await;
    submit(
        &server,
        &owner,
        json!({"action":"create","path":"guides/sub/b.md","summary":"S","content":"B"}),
    )
    .await;
    submit(
        &server,
        &owner,
        json!({"action":"create","path":"notes/c.md","summary":"S","content":"C"}),
    )
    .await;
    assert_folder_filter_and_batch_filter(&server, &owner).await;
    assert_pagination_and_validation(&server, &owner).await;
}

async fn assert_folder_filter_and_batch_filter(server: &Server, owner: &Value) {
    let folder = list_page(
        server,
        owner,
        &proposals_path(),
        &[("by", "folder"), ("folder", "guides/")],
    )
    .await;
    assert_eq!(folder["items"].as_array().unwrap().len(), 1);
    assert_eq!(folder["items"][0]["kind"], "folder");
    assert_eq!(folder["items"][0]["folder"], "guides");
    assert_eq!(folder["items"][0]["proposals"].as_array().unwrap().len(), 1);
    let batch = list_page(
        server,
        owner,
        &proposals_path(),
        &[("batch", &request_key(2))],
    )
    .await;
    assert_eq!(batch["items"].as_array().unwrap().len(), 1);
    assert_eq!(batch["items"][0]["request"]["key"], request_key(2));
    let unmatched = list_page(server, owner, &proposals_path(), &[("batch", "R-999")]).await;
    assert_eq!(unmatched["items"], json!([]));
    assert_eq!(unmatched["next_cursor"], Value::Null);
}

async fn assert_pagination_and_validation(server: &Server, owner: &Value) {
    let p1 = list_page(
        server,
        owner,
        &proposals_path(),
        &[("by", "folder"), ("limit", "1")],
    )
    .await;
    let cursor = p1["next_cursor"].as_str().unwrap();
    let p2 = list_page(
        server,
        owner,
        &proposals_path(),
        &[("by", "folder"), ("limit", "1"), ("cursor", cursor)],
    )
    .await;
    assert_ne!(p1["items"][0]["folder"], p2["items"][0]["folder"]);
    assert!(p2["next_cursor"].as_str().is_some());
    assert_problem(
        list_response(&proposals_path(), server, owner, &[("by", "invalid")]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

#[tokio::test]
async fn list_knowledge_proposals_orders_sections_and_hides_undecidable_proposals() {
    let (server, owner, charlie) = three_people_setup().await;
    let charlie_agent = authorize_for(&server, &charlie, "Quill").await;
    seed(&server, &owner, "policies/RuleTarget").await;
    submit(&server, &charlie, creation("CharlieOne")).await;
    submit(
        &server,
        &owner,
        json!({"action":"change","version":1,"target_key":knowledge_key(1),"rule":true}),
    )
    .await;
    submit(
        &server,
        &charlie_agent,
        json!({"action":"create","path":"CharlieTwo","summary":"S","content":"C","rationale":"R"}),
    )
    .await;
    submit(&server, &charlie, creation("CharlieThree")).await;
    assert_owner_sections(&server, &owner).await;
    assert_contributor_and_viewer_views(&server, &owner, &charlie).await;
}

async fn three_people_setup() -> (Server, Value, Value) {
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
    for (person, role) in [("bob", "admin"), ("charlie", "contributor")] {
        let res = request(
            &server,
            &owner,
            Method::POST,
            &format!("{}/members", namespace_space_path("team")),
            json!({"person": person, "role": role}),
        )
        .await;
        assert_eq!(res.status(), StatusCode::CREATED);
    }
    let _bob = login(&server, "bob").await;
    let charlie = login(&server, "charlie").await;
    (server, owner, charlie)
}

async fn assert_owner_sections(server: &Server, owner: &Value) {
    let page = list_page(server, owner, &proposals_path(), &[]).await;
    let sections: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["section"].as_str().unwrap())
        .collect();
    assert_eq!(
        sections,
        [
            "waiting_on_you",
            "waiting_on_you",
            "also_decide",
            "own_party"
        ]
    );
}

async fn assert_contributor_and_viewer_views(server: &Server, owner: &Value, charlie: &Value) {
    let page = list_page(server, charlie, &proposals_path(), &[]).await;
    assert_eq!(page["hidden_rules"], 1);
    assert_eq!(
        page["hidden_rules_line"],
        "1 Rule change waits for an owner or admin"
    );
    let sections: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["section"].as_str().unwrap())
        .collect();
    assert_eq!(sections, ["own_party", "own_party", "own_party"]);
    assert!(!page["items"].to_string().contains("RuleTarget"));
    assert!(page["items"][0].get("viewed_count").is_none());
    assert_eq!(
        page["items"][0]["own_party_reason"],
        "You proposed this, so an owner or admin approves it"
    );
    assert_eq!(page["items"][0]["proposals"][0]["viewed"], false);
    assert_eq!(
        page["items"][0]["proposals"][0]["decisions"][0]["operation"],
        "decline_knowledge"
    );
    assert_eq!(
        page["items"][0]["proposals"][0]["decisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        page["items"][1]["own_party_reason"],
        "Your agent proposed this, so an owner or admin approves it"
    );
    let viewer_res = request(
        server,
        owner,
        Method::PATCH,
        &format!("{}/members/charlie", namespace_space_path("team")),
        json!({"role": "viewer", "confirm": true}),
    )
    .await;
    assert_eq!(viewer_res.status(), StatusCode::OK);
    let viewer = list_page(server, charlie, &proposals_path(), &[]).await;
    assert_eq!(viewer["items"], json!([]));
    assert_eq!(viewer["other_people"], 3);
    assert_eq!(
        viewer["other_people_line"],
        "3 changes waiting on other people"
    );
    assert_eq!(viewer["waits"]["total"], 3);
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

use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::helpers::{
    NEWEST_VERSION, Server, assert_problem, authorize_for, authorize_for_client, call, call_error,
    decode_claims, invoke, knowledge_key, list_page, login, millis, named_agent_id, request,
};
use crate::idempotency;
use crate::tasks::helpers::{create as create_task, space_member, tasks_path};

use super::helpers::{
    body, by_key, creation, knowledge_path, read, requests_path, setup, submit_path,
};

#[tokio::test]
async fn proposal_batches_expose_parent_children_and_proposed_entry_identity() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let response = request(
        &server,
        &agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":[{"action":"create","path":"One","summary":"Summary","content":"Content","rationale":"Improve the guide"},{"action":"create","path":"Two","summary":"Summary","content":"Content","rationale":"Improve the guide"}]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let batch = response.json::<Value>().await.unwrap();
    let parent = &batch["requests"][0];
    assert_eq!(batch["requests"].as_array().unwrap().len(), 1);
    assert_eq!(parent["proposals"].as_array().unwrap().len(), 2);
    assert_eq!(parent["proposal_ids"].as_array().unwrap().len(), 2);
    assert_eq!(parent["target"], Value::Null);
    assert_eq!(parent["waits_on"]["name"], "alice");
    let target = &parent["proposals"][0]["target"];
    assert_eq!(target["kind"], "entry");
    assert_eq!(target["key"], knowledge_key(1));
    assert_eq!(target["path"], "One");
    assert_eq!(target["title"], "One");
    assert_eq!(target["version"], Value::Null);
    let path = format!("{}/{}", knowledge_path(), target["id"].as_str().unwrap());
    assert_proposed_visibility(&server, &owner, &agent, &path).await;

    let child = parent["proposals"][0]["id"].as_str().unwrap();
    let decision = format!("{}/proposals/{child}/approve", knowledge_path());
    let partial = body(
        request(
            &server,
            &owner,
            Method::POST,
            &decision,
            json!({"hash":parent["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(partial["id"], parent["id"]);
    assert_eq!(partial["status"], "pending");
    assert_eq!(partial["proposals"][0]["status"], "approved");
    assert_eq!(partial["proposals"][1]["status"], "pending");
    assert_eq!(partial["proposals"][0]["target"]["id"], target["id"]);
    let effective = list_page(&server, &owner, &path, &[]).await;
    assert_eq!(effective["key"], target["key"]);
    assert_eq!(effective["version"], 1);
    assert_partial_withdrawal(&server, &agent, parent, &partial).await;
    assert_human_batch(&server, &owner, &agent).await;
    assert_batch_selectors(&server, &owner, &agent).await;
    assert_request_schema(&server).await;
    assert_never_effective(&server, &owner).await;
    server.stop().await;
}

async fn assert_mcp_withdrawal(
    server: &Server,
    agent: &Value,
    (first, other): (&Value, &Value),
    ids: &[Value],
    revised: &Value,
) {
    let args =
        json!({"request_id":first["id"],"proposal_id":ids[1],"idempotency_key":Uuid::now_v7()});
    let withdrawn = call(server, agent, "withdraw_request", args.clone()).await;
    assert_eq!(withdrawn["outcome"], "done");
    assert_eq!(withdrawn["status"], "pending");
    assert_eq!(withdrawn["proposals"][1]["status"], "withdrawn");
    assert_eq!(withdrawn["proposals"][0], revised["proposals"][0]);
    assert_eq!(
        call(server, agent, "withdraw_request", args.clone()).await,
        withdrawn
    );
    let mut changed = args.clone();
    changed["proposal_id"] = ids[0].clone();
    assert_eq!(
        call_error(server, agent, "withdraw_request", changed).await["code"],
        "idempotency.key_reused"
    );
    for invalid in [ids[1].clone(), other["proposals"][0]["id"].clone()] {
        let error = call_error(
            server,
            agent,
            "withdraw_request",
            json!({"request_id":first["id"],"proposal_id":invalid}),
        )
        .await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "proposal_id");
    }
}

async fn assert_partial_withdrawal(
    server: &Server,
    agent: &Value,
    parent: &Value,
    partial: &Value,
) {
    let withdrawal = format!("{}/withdraw", by_key(parent["id"].as_str().unwrap()));
    let (closed, _) = idempotency::replay(
        server,
        agent,
        (Method::POST, &withdrawal),
        (
            json!({"proposal": parent["proposals"][1]["id"]}),
            Some(json!({})),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(closed["status"], "resolved");
    assert_eq!(closed["decided_by"], partial["proposals"][0]["decided_by"]);
    assert_eq!(closed["decided_at"], partial["proposals"][0]["decided_at"]);
    assert_problem(
        request(server, agent, Method::POST, &withdrawal, json!({})).await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
}

async fn assert_proposed_visibility(server: &Server, owner: &Value, agent: &Value, path: &str) {
    assert_problem(
        request(server, agent, Method::GET, path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let proposed = list_page(server, owner, path, &[]).await;
    assert_eq!(proposed["state"], "proposed");
    assert_eq!(proposed["version"], Value::Null);
    assert_eq!(proposed["content"], Value::Null);
}

async fn assert_human_batch(server: &Server, owner: &Value, agent: &Value) {
    let task = create_task(server, agent, "team", "Human proposals").await;
    let response = request(server, owner, Method::POST, &submit_path(), json!({"task_id":task["task_id"],"proposals":[creation("Human one"),creation("Human two")]})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let humans = response.json::<Value>().await.unwrap();
    assert_eq!(humans["requests"].as_array().unwrap().len(), 2);
    assert_ne!(humans["requests"][0]["id"], humans["requests"][1]["id"]);
    for request in humans["requests"].as_array().unwrap() {
        assert_eq!(request["proposals"].as_array().unwrap().len(), 1);
        assert!(request["target"].is_object());
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one MCP batch lifecycle checks child revisions, replay and withdrawal"
)]
async fn mcp_revision_and_replays_keep_selected_child_in_task_batch() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Writer").await;
    let task = create_task(&server, &agent, "team", "Three proposals").await;
    let first_arguments = json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"create","path":"First","summary":"First","content":"First body","idempotency_key":Uuid::now_v7()});
    let first = call(
        &server,
        &agent,
        "propose_knowledge",
        first_arguments.clone(),
    )
    .await;
    let mut ids = vec![first["proposal_ids"][0].clone()];
    for name in ["Middle", "Last"] {
        let next = call(&server, &agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"create","path":name,"summary":name,"content":name})).await;
        assert_eq!(next["id"], first["id"]);
        assert_eq!(next["waits_on"], first["waits_on"]);
        ids.push(next["proposal_ids"][0].clone());
    }
    let revision_arguments = json!({"request_id":first["id"],"proposal_id":ids[1],"content":"Revised middle","idempotency_key":Uuid::now_v7()});
    let revised = call(
        &server,
        &agent,
        "revise_request",
        revision_arguments.clone(),
    )
    .await;
    assert_eq!(revised["proposal_id"], ids[1]);
    assert_eq!(revised["target"], Value::Null);
    assert_eq!(revised["proposals"][0]["revision"], 1);
    assert_eq!(revised["proposals"][1]["revision"], 2);
    assert_eq!(revised["proposals"][2]["revision"], 1);
    assert_eq!(revised["proposals"][0]["new_content"], "First body");
    assert_eq!(revised["proposals"][1]["new_content"], "Revised middle");
    assert_eq!(revised["proposals"][2]["new_content"], "Last");
    let repeated = call(&server, &agent, "propose_knowledge", first_arguments).await;
    assert_eq!(repeated["proposal_ids"], json!([ids[0]]));
    assert_eq!(repeated["proposals"].as_array().unwrap().len(), 3);
    let repeat_revision = call(&server, &agent, "revise_request", revision_arguments).await;
    assert_eq!(repeat_revision["proposal_id"], ids[1]);
    assert_eq!(repeat_revision["proposals"][1]["revision"], 2);
    let another_task = create_task(&server, &agent, "team", "Another batch").await;
    let other = call(&server, &agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":another_task["task_id"],"action":"create","path":"Other","summary":"Other","content":"Other"})).await;
    assert_eq!(
        call_error(
            &server,
            &agent,
            "revise_request",
            json!({"request_id":other["id"],"proposal_id":ids[1],"summary":"Wrong parent"})
        )
        .await["code"],
        "not_found.generic"
    );
    let web = read(&server, &owner, first["id"].as_str().unwrap()).await;
    for (index, child) in web["proposals"].as_array().unwrap().iter().enumerate() {
        assert_eq!(child["id"], ids[index]);
        assert_eq!(
            child["decisions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|decision| decision["operation"].clone())
                .collect::<Vec<_>>(),
            vec![json!("approve"), json!("decline")]
        );
    }
    assert_mcp_withdrawal(&server, &agent, (&first, &other), &ids, &revised).await;
    server.stop().await;
}

#[tokio::test]
async fn asking_agent_hears_new_waiter_in_next_unrelated_tool_response() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let initial = super::helpers::submit(&server, &owner, creation("Initial")).await;
    let agent = authorize_for(&server, &owner, "Asking agent").await;
    let task = create_task(&server, &agent, "team", "Pass this request").await;
    let asked = call(&server, &agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"create","path":"Asked","summary":"Review","content":"Body"})).await;
    assert_ne!(asked["waits_on"]["id"], initial["waits_on"]["id"]);
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    let result = invoke(
        &server,
        &agent,
        "list_knowledge",
        json!({"space_id":server.space_id()}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(result["isError"], false);
    let arrivals = &result["structuredContent"]["arrived"]["items"];
    assert_eq!(arrivals.as_array().unwrap().len(), 1);
    assert_eq!(arrivals[0]["request_id"], asked["id"]);
    assert_eq!(arrivals[0]["waits_on"], initial["waits_on"]);
    assert!(
        arrivals[0]["words"]
            .as_str()
            .unwrap()
            .contains("now waits on alice")
    );
    assert!(result["content"].as_array().unwrap().iter().any(|content| {
        content["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Arrived\n") && text.contains("alice"))
    }));
    let peer = authorize_for(&server, &owner, "Unrelated agent").await;
    let unrelated = call(
        &server,
        &peer,
        "list_knowledge",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert!(unrelated.get("arrived").is_none());
    server.stop().await;
}

#[tokio::test]
async fn two_sessions_of_same_agent_receive_only_held_task_arrivals_and_claim_moves_them() {
    let (server, owner) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let initial = super::helpers::submit(&server, &owner, creation("Initial")).await;
    let client = server.register_client("Session agent").await;
    let agent = authorize_for_client(&server, &client, &owner).await.tokens;
    let agent_two = authorize_for_client(&server, &client, &owner).await.tokens;
    assert_eq!(
        named_agent_id(&server, &agent).await,
        named_agent_id(&server, &agent_two).await
    );

    let task_1 = create_mcp_task(&server, &agent, "Session A task", Some("sess-a")).await;
    let task_2 = create_mcp_task(&server, &agent, "Session B task", Some("sess-b")).await;
    let task_3 = create_mcp_task(&server, &agent_two, "Second sign-in task", None).await;
    let req_2 = call(
        &server,
        &agent,
        "propose_knowledge",
        json!({"rationale":"Session B guide","task_id":task_2["task_id"],"action":"create","path":"Session B entry","summary":"Review","content":"Body","session_id":"sess-b"}),
    )
    .await;
    let bob_id = req_2["waits_on"]["id"].as_str().unwrap();
    assert_ne!(bob_id, initial["waits_on"]["id"].as_str().unwrap());
    let req_1 = call(
        &server,
        &agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":bob_id,"task_id":task_1["task_id"],"question":"Session A question?","wait":false,"session_id":"sess-a"}),
    )
    .await;
    let req_3 = call(
        &server,
        &agent_two,
        "ask_question",
        json!({"space_id":server.space_id(),"to":bob_id,"task_id":task_3["task_id"],"question":"Default session question?","wait":false}),
    )
    .await;

    let owner_id = initial["waits_on"]["id"].as_str().unwrap();
    let (q_x, q_y) = ask_pre_claim_questions(&server, &agent, owner_id, (&task_1, &task_2)).await;

    space_member(&server, &owner, Method::PATCH, "viewer").await;
    assert_initial_session_arrivals(&server, (&agent, &agent_two), (&req_1, &req_2, &req_3)).await;

    answer_request(&server, &owner, q_x["id"].as_str().unwrap(), "Answer X").await;
    answer_request(&server, &owner, q_y["id"].as_str().unwrap(), "Answer Y").await;
    assert_mcp_arrivals(&server, &agent, Some("sess-b"), &[&q_y["id"]]).await;

    assert_claim_moves_mcp_arrivals(
        &server,
        (&owner, &agent, &agent_two),
        (&task_1, owner_id),
        (&req_1, &q_x),
    )
    .await;
    let fresh = call(
        &server,
        &agent,
        "list_arrivals",
        json!({"session_id": "sess-fresh"}),
    )
    .await;
    assert_eq!(fresh["items"], json!([]), "{fresh}");
    server.stop().await;
}

async fn ask_pre_claim_questions(
    server: &Server,
    agent: &Value,
    owner_id: &str,
    (task_1, task_2): (&Value, &Value),
) -> (Value, Value) {
    let q_x = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":owner_id,"task_id":task_1["task_id"],"question":"X before claim?","wait":false,"session_id":"sess-a"}),
    )
    .await;
    let q_y = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":owner_id,"task_id":task_2["task_id"],"question":"Y before claim?","wait":false,"session_id":"sess-b"}),
    )
    .await;
    (q_x, q_y)
}

async fn assert_initial_session_arrivals(
    server: &Server,
    (agent, agent_two): (&Value, &Value),
    (req_1, req_2, req_3): (&Value, &Value, &Value),
) {
    assert_mcp_arrivals(server, agent, Some("sess-a"), &[&req_1["id"]]).await;
    assert_mcp_arrivals(server, agent, Some("sess-a"), &[]).await;
    assert_mcp_arrivals(server, agent, Some("sess-b"), &[&req_2["id"]]).await;
    assert_mcp_arrivals(server, agent, Some("sess-b"), &[]).await;
    assert_mcp_arrivals(server, agent_two, None, &[&req_3["id"]]).await;
    assert_mcp_arrivals(server, agent_two, None, &[]).await;
}

async fn answer_request(server: &Server, owner: &Value, request_id: &str, text: &str) {
    let path = format!("{}/{request_id}/answer", requests_path());
    body(
        request(server, owner, Method::POST, &path, json!({"text": text})).await,
        StatusCode::OK,
    )
    .await;
}

async fn assert_claim_moves_mcp_arrivals(
    server: &Server,
    (owner, agent, agent_two): (&Value, &Value, &Value),
    (task_1, owner_id): (&Value, &str),
    (req_1, q_x): (&Value, &Value),
) {
    assert_claim_renew_preserves_arrivals(server, agent, task_1, q_x).await;
    let moved = invoke(
        server,
        agent,
        "claim_task",
        json!({"task_id":task_1["task_id"],"session_id":"sess-b"}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(moved["isError"], false, "{moved}");
    assert_arrived_ids(&moved, &[&q_x["id"]]);
    assert!(moved["content"].as_array().unwrap().iter().any(|block| {
        block["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Arrived\n") && text.contains("Answer X"))
    }));
    assert_mcp_arrivals(server, agent, Some("sess-a"), &[]).await;

    answer_request(server, owner, req_1["id"].as_str().unwrap(), "Next").await;
    assert_mcp_arrivals(server, agent, Some("sess-b"), &[&req_1["id"]]).await;
    assert_mcp_arrivals(server, agent, Some("sess-a"), &[]).await;

    let q_z = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":owner_id,"task_id":task_1["task_id"],"question":"Z for agent_two?","wait":false,"session_id":"sess-b"}),
    )
    .await;
    answer_request(server, owner, q_z["id"].as_str().unwrap(), "Answer Z").await;

    let default_moved = invoke(
        server,
        agent_two,
        "claim_task",
        json!({"task_id":task_1["task_id"]}),
        NEWEST_VERSION,
    )
    .await;
    assert_arrived_ids(&default_moved, &[&q_z["id"]]);
    assert_mcp_arrivals(server, agent, Some("sess-b"), &[]).await;
}

async fn assert_claim_renew_preserves_arrivals(
    server: &Server,
    agent: &Value,
    task_1: &Value,
    q_x: &Value,
) {
    let task_id = task_1["task_id"].as_str().unwrap();
    let claim_path = format!("{}/{task_id}/claim", tasks_path());
    let initial_a = call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"sess-a"}),
    )
    .await;
    assert_eq!(
        initial_a["items"][0]["request_id"], q_x["id"],
        "{initial_a}"
    );
    let qx_arrival_id = initial_a["items"][0]["id"].clone();
    assert_unmoved_arrival_for_renew(server, agent, &qx_arrival_id).await;
    let mut prev_lapses_at: Option<i64> = None;
    for session_id in ["sess-b", "sess-a"] {
        prev_lapses_at = Some(
            assert_one_session_renew(
                server,
                agent,
                (task_id, &claim_path, session_id, &qx_arrival_id),
                prev_lapses_at,
            )
            .await,
        );
    }
    let problem = assert_problem(
        request(
            server,
            agent,
            Method::POST,
            &claim_path,
            json!({"session_id":"sess-a"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "session_id", "{problem}");
    assert_web_claim_renew_idempotency(server, agent, &claim_path).await;
    assert_mcp_claim_renew_idempotency(server, agent, task_id).await;
}

async fn assert_one_session_renew(
    server: &Server,
    agent: &Value,
    (task_id, claim_path, session_id, qx_arrival_id): (&str, &str, &str, &Value),
    prev_lapses_at: Option<i64>,
) -> i64 {
    if prev_lapses_at.is_some() {
        sleep(Duration::from_millis(5)).await;
    }
    let args = json!({"task_id":task_id,"renew":true,"session_id":session_id});
    let renewed = invoke(server, agent, "claim_task", args, NEWEST_VERSION).await;
    assert_eq!(renewed["isError"], false, "{renewed}");
    assert!(renewed["structuredContent"].get("arrived").is_none());
    let blocks = renewed["content"].as_array().unwrap();
    assert!(blocks.iter().all(|block| {
        !block["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Arrived\n"))
    }));
    let mcp_lapses = renewed["structuredContent"]["claim"]["lapses_at"]
        .as_i64()
        .unwrap();
    if let Some(before) = prev_lapses_at {
        assert!(mcp_lapses > before, "{mcp_lapses} <= {before}");
        sleep(Duration::from_millis(5)).await;
    }
    assert_unmoved_arrival_for_renew(server, agent, qx_arrival_id).await;
    let body = json!({"renew":true,"session_id":session_id});
    let response = request(server, agent, Method::POST, claim_path, body).await;
    assert_eq!(response.status(), StatusCode::OK);
    let parsed = response.json::<Value>().await.unwrap();
    assert_eq!(parsed["outcome"], "done", "{parsed}");
    assert!(parsed.get("arrived").is_none(), "{parsed}");
    let web_lapses = millis(&parsed["claim"]["lapses_at"]).as_i64().unwrap();
    if prev_lapses_at.is_some() {
        assert!(web_lapses > mcp_lapses, "{web_lapses} <= {mcp_lapses}");
    } else {
        assert_eq!(web_lapses, mcp_lapses);
    }
    assert_unmoved_arrival_for_renew(server, agent, qx_arrival_id).await;
    mcp_lapses
}

async fn assert_unmoved_arrival_for_renew(server: &Server, agent: &Value, qx_arrival_id: &Value) {
    let listed_a = call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"sess-a"}),
    )
    .await;
    assert_eq!(listed_a["items"].as_array().unwrap().len(), 1, "{listed_a}");
    assert_eq!(listed_a["items"][0]["id"], *qx_arrival_id, "{listed_a}");
    let listed_b = call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"sess-b"}),
    )
    .await;
    assert_eq!(listed_b["items"], json!([]), "{listed_b}");
}

async fn assert_web_claim_renew_idempotency(server: &Server, agent: &Value, claim_path: &str) {
    let web_key = Uuid::now_v7().to_string();
    let noop = send_claim_renew(server, agent, claim_path, &web_key, Some("sess-b")).await;
    assert_eq!(noop.status(), StatusCode::OK);
    let noop_lapses = millis(&noop.json::<Value>().await.unwrap()["claim"]["lapses_at"])
        .as_i64()
        .unwrap();
    sleep(Duration::from_millis(5)).await;
    assert_problem(
        send_claim_renew(server, agent, claim_path, &web_key, Some("sess-a")).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let fresh_key = Uuid::now_v7().to_string();
    let renewed = send_claim_renew(server, agent, claim_path, &fresh_key, Some("sess-a")).await;
    assert_eq!(renewed.status(), StatusCode::OK);
    let renewed_lapses = millis(&renewed.json::<Value>().await.unwrap()["claim"]["lapses_at"])
        .as_i64()
        .unwrap();
    assert!(
        renewed_lapses > noop_lapses,
        "{renewed_lapses} <= {noop_lapses}"
    );
    assert_web_default_claim_renew_idempotency(server, agent, claim_path).await;
}

async fn assert_web_default_claim_renew_idempotency(
    server: &Server,
    agent: &Value,
    claim_path: &str,
) {
    let sign_in_id = decode_claims(agent["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let default_key = Uuid::now_v7().to_string();
    for session in [None, Some(sign_in_id.as_str())] {
        assert_eq!(
            send_claim_renew(server, agent, claim_path, &default_key, session)
                .await
                .status(),
            StatusCode::OK
        );
    }
    assert_problem(
        send_claim_renew(server, agent, claim_path, &default_key, Some("sess-a")).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
}

async fn send_claim_renew(
    server: &Server,
    agent: &Value,
    claim_path: &str,
    key: &str,
    session_id: Option<&str>,
) -> reqwest::Response {
    let body = match session_id {
        Some(session_id) => json!({"renew":true,"session_id":session_id}),
        None => json!({"renew":true}),
    };
    idempotency::send(server, agent, (Method::POST, claim_path, key), body).await
}

async fn assert_mcp_claim_renew_idempotency(server: &Server, agent: &Value, task_id: &str) {
    let sign_in_id = decode_claims(agent["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let mcp_key = Uuid::now_v7().to_string();
    call(
        server,
        agent,
        "claim_task",
        json!({"task_id":task_id,"renew":true,"session_id":"sess-b","idempotency_key":mcp_key}),
    )
    .await;
    assert_eq!(
        call_error(
            server,
            agent,
            "claim_task",
            json!({"task_id":task_id,"renew":true,"session_id":"sess-a","idempotency_key":mcp_key}),
        )
        .await["code"],
        "idempotency.key_reused"
    );
    let default_key = Uuid::now_v7().to_string();
    for args in [
        json!({"task_id":task_id,"renew":true,"idempotency_key":default_key}),
        json!({"task_id":task_id,"renew":true,"session_id":sign_in_id,"idempotency_key":default_key}),
    ] {
        call(server, agent, "claim_task", args).await;
    }
    assert_eq!(
        call_error(
            server,
            agent,
            "claim_task",
            json!({"task_id":task_id,"renew":true,"session_id":"sess-a","idempotency_key":default_key}),
        )
        .await["code"],
        "idempotency.key_reused"
    );
}

async fn create_mcp_task(
    server: &Server,
    tokens: &Value,
    title: &str,
    session_id: Option<&str>,
) -> Value {
    let mut args = json!({"space_id":server.space_id(),"title":title});
    if let Some(session_id) = session_id {
        args["session_id"] = json!(session_id);
    }
    call(server, tokens, "create_task", args).await
}

async fn assert_mcp_arrivals(
    server: &Server,
    tokens: &Value,
    session_id: Option<&str>,
    expected: &[&Value],
) {
    let mut args = json!({"space_id":server.space_id()});
    if let Some(session_id) = session_id {
        args["session_id"] = json!(session_id);
    }
    let result = invoke(server, tokens, "list_knowledge", args, NEWEST_VERSION).await;
    assert_eq!(result["isError"], false, "{result}");
    assert_arrived_ids(&result, expected);
}

fn assert_arrived_ids(result: &Value, expected: &[&Value]) {
    if expected.is_empty() {
        assert!(
            result["structuredContent"].get("arrived").is_none(),
            "{result}"
        );
        return;
    }
    let items = result["structuredContent"]["arrived"]["items"]
        .as_array()
        .unwrap();
    let actual: BTreeSet<_> = items
        .iter()
        .map(|item| item["request_id"].as_str().unwrap())
        .collect();
    let wanted: BTreeSet<_> = expected.iter().map(|id| id.as_str().unwrap()).collect();
    assert_eq!(actual, wanted, "{result}");
}

async fn assert_no_effective_writes(server: &Server, owner: &Value, target: &Value, parent: &str) {
    let root = knowledge_path();
    let path = format!("{root}/{}", target["id"].as_str().unwrap());
    let mut actual = Vec::new();
    for state in ["proposed", "declined"] {
        if state == "declined" {
            super::helpers::reject(server, owner, parent).await;
        }
        for (method, target_path, input) in [
            (
                Method::PATCH,
                path.to_owned(),
                json!({"version":1,"summary":"No effective entry"}),
            ),
            (Method::DELETE, format!("{path}?version=1"), Value::Null),
            (
                Method::POST,
                format!("{path}/restore"),
                json!({"version":1,"from":1}),
            ),
        ] {
            let response = request(server, owner, method, &target_path, input).await;
            let status = response.status().as_u16();
            let body = response.json::<Value>().await.unwrap();
            actual.push((status, body["code"].clone()));
        }
    }
    assert_eq!(actual, vec![(404, json!("not_found.generic")); 6]);
    assert_declined_entry_probes(server, owner, &root, &path, target).await;
}

async fn assert_declined_entry_probes(
    server: &Server,
    owner: &Value,
    root: &str,
    declined_path: &str,
    target: &Value,
) {
    let missing = format!("{root}/never-effective-missing");
    for probe_path in [declined_path, &missing] {
        for (method, url, expected, code) in [
            (
                Method::PUT,
                probe_path.to_owned(),
                StatusCode::METHOD_NOT_ALLOWED,
                "validation.method_not_allowed",
            ),
            (
                Method::DELETE,
                format!("{probe_path}/history"),
                StatusCode::BAD_REQUEST,
                "validation.malformed",
            ),
        ] {
            let response = request(server, owner, method, &url, Value::Null).await;
            assert_problem(response, expected, code).await;
        }
    }
    for field in ["id", "key", "path"] {
        let url = format!("{root}/{}", target[field].as_str().unwrap());
        assert_problem(
            request(server, owner, Method::GET, &url, Value::Null).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
        assert_eq!(
            request(server, owner, Method::HEAD, &url, Value::Null)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }
}

async fn assert_batch_selectors(server: &Server, owner: &Value, agent: &Value) {
    for status in ["approved", "rejected", "bogus"] {
        let path = format!("{}?status={status}", super::helpers::requests_path());
        let refused = assert_problem(
            request(server, owner, Method::GET, &path, Value::Null).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(refused["errors"][0]["field"], "status");
        assert!(
            refused["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .contains("resolved")
        );
    }
    let empty = assert_problem(
        request(
            server,
            agent,
            Method::POST,
            &submit_path(),
            json!({"proposals":[]}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(empty["errors"][0]["field"], "proposals");
    for verb in ["approve", "decline"] {
        assert_problem(
            request(
                server,
                owner,
                Method::POST,
                &format!("{}/proposals/R-1/{verb}", knowledge_path()),
                if verb == "approve" {
                    json!({"hash":"unread"})
                } else {
                    json!({"hash":"unread","text":"No parent decisions"})
                },
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

async fn assert_request_schema(server: &Server) {
    let response = server
        .client
        .get(format!(
            "http://{}/openapi.json",
            server.internal_listen_address
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let document = response.json::<Value>().await.unwrap();
    for (path, method) in [
        (
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw",
            "post",
        ),
        (
            "/v1/namespaces/{namespace}/requests/{request}/withdraw",
            "post",
        ),
        ("/v1/namespaces/{namespace}/requests", "get"),
        ("/v1/namespaces/{namespace}/requests/{request}", "get"),
        (
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
            "post",
        ),
        ("/v1/namespaces/{namespace}/spaces/{space}/files", "get"),
        (
            "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
            "get",
        ),
    ] {
        let operation = &document["paths"][path][method];
        assert!(operation.is_object(), "{method} {path}");
        let statuses: &[&str] = if path.ends_with("/withdraw") {
            &[
                "400", "401", "402", "403", "404", "409", "413", "415", "422", "429", "500", "501",
                "503",
            ]
        } else {
            &["401", "403", "404", "500"]
        };
        for &status in statuses {
            let content = &operation["responses"][status]["content"];
            assert!(
                content["application/problem+json"].is_object(),
                "{method} {path} {status}"
            );
            assert!(
                content.get("application/json").is_none(),
                "{method} {path} {status} json"
            );
        }
    }
    assert_request_schema_fields(&document["components"]["schemas"]);
    assert_waiting_schema_fields(&document["components"]["schemas"]);
}

fn assert_waiting_schema_fields(schemas: &Value) {
    let waiting = &schemas["WaitingResponse"]["properties"];
    for field in ["head", "also_decide_count", "counts"] {
        assert_ne!(
            waiting[field]["nullable"],
            json!(true),
            "WaitingResponse.{field}"
        );
        assert!(
            waiting[field].get("oneOf").is_none(),
            "WaitingResponse.{field}"
        );
    }
    let reject = &schemas["RejectRequest"]["properties"];
    for field in ["reason", "duplicate_of", "text"] {
        assert!(
            !reject[field].to_string().contains("null"),
            "RejectRequest.{field}: {}",
            reject[field]
        );
    }
}

fn assert_request_schema_fields(schemas: &Value) {
    for (schema, fields) in [
        ("SubmitRequest", &["proposals"][..]),
        (
            "PersonRequestListItemResponse",
            &[
                "waits_on",
                "proposals",
                "assignments",
                "kind",
                "verb",
                "space",
                "blocking",
                "task",
                "agent_open_count",
            ][..],
        ),
        (
            "KnowledgeProposalResponse",
            &[
                "id",
                "target",
                "revision",
                "status",
                "clear_name",
                "decisions",
            ][..],
        ),
        (
            "RequestAssignmentResponse",
            &["from", "to", "cause", "at"][..],
        ),
        ("ReviseRequest", &["proposal_id"][..]),
        ("KnowledgeEntryResponse", &["state", "path", "name"][..]),
        ("ResolvedWaitingResponse", &["decided_by", "decided_at"][..]),
        (
            "FileDetailResponse",
            &[
                "id",
                "key",
                "name",
                "title",
                "kind",
                "space",
                "task",
                "attached_to",
            ][..],
        ),
    ] {
        let required = required_schema_fields(schemas, schema);
        for field in fields {
            assert!(required.contains(&(*field).to_owned()), "{schema}.{field}");
        }
    }
}

fn required_schema_fields(schemas: &Value, schema: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let entry = &schemas[schema];
    assert!(entry.is_object(), "Missing schema: {schema}");
    if let Some(required) = entry["required"].as_array() {
        fields.extend(
            required
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned)),
        );
    }
    if let Some(all_of) = entry["allOf"].as_array() {
        for part in all_of {
            if let Some(required) = part["required"].as_array() {
                fields.extend(
                    required
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned)),
                );
            }
            if let Some(reference) = part["$ref"].as_str()
                && let Some(target) = reference.strip_prefix("#/components/schemas/")
            {
                fields.extend(required_schema_fields(schemas, target));
            }
        }
    }
    fields
}

async fn assert_never_effective(server: &Server, owner: &Value) {
    let probe = super::helpers::submit(server, owner, creation("Never effective")).await;
    assert_no_effective_writes(
        server,
        owner,
        &probe["target"],
        probe["key"].as_str().unwrap(),
    )
    .await;
}

#[tokio::test]
async fn entry_removal_settles_only_parents_with_no_pending_proposals() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let decider = login(&server, "bob").await;
    let first = super::helpers::seed(&server, &owner, "Removed").await;
    let second = super::helpers::seed(&server, &owner, "Surviving").await;
    let mut parents = Vec::new();
    for mode in ["stale", "resolved", "pending"] {
        let parent = submit_stale_parent(&server, &agent, (&first, &second), mode).await;
        if mode == "resolved" {
            let child = &parent["proposals"][1];
            super::decline_code(
                &server,
                &decider,
                child,
                json!({"hash":child["hash"],"reason":"not_needed"}),
            )
            .await;
        }
        parents.push((mode, parent));
    }
    super::helpers::delete_entry(&server, &owner, first["key"].as_str().unwrap()).await;
    let mut statuses = Vec::new();
    for (mode, parent) in parents {
        let result = read(&server, &owner, parent["key"].as_str().unwrap()).await;
        statuses.push((
            json!(mode),
            result["status"].clone(),
            result["proposals"][0]["status"].clone(),
            result["decided_by"].clone(),
        ));
    }
    assert_eq!(
        statuses,
        vec![
            (json!("stale"), json!("stale"), json!("stale"), Value::Null),
            (
                json!("resolved"),
                json!("resolved"),
                json!("stale"),
                json!("bob")
            ),
            (
                json!("pending"),
                json!("pending"),
                json!("stale"),
                Value::Null
            ),
        ]
    );
}

async fn submit_stale_parent(
    server: &Server,
    agent: &Value,
    (first, second): (&Value, &Value),
    mode: &str,
) -> Value {
    let mut proposals = vec![
        json!({"action":"change","version":1,"target_key":first["key"],"content":"Proposed","rationale":"Improve the guide"}),
    ];
    if mode != "stale" {
        proposals.push(json!({"action":"change","version":1,"target_key":second["key"],"content":"Sibling","rationale":"Improve the guide"}));
    }
    let batch = request(
        server,
        agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":proposals}),
    )
    .await;
    assert_eq!(batch.status(), StatusCode::CREATED);
    let batch = batch.json::<Value>().await.unwrap();
    batch["requests"][0].clone()
}

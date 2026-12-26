use std::collections::BTreeSet;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, assert_problem, authorize_for, authorize_for_client, call,
    call_error, create_password_session_ok, done_result, invoke, knowledge_key, list, list_page,
    login, named_agent_id, namespace_path, request, web_page,
};
use crate::idempotency;
use crate::tasks::helpers::{create as create_task, space_member};

use super::helpers::{
    body, by_key, change_entry, creation, knowledge_path, read, reject, requests_path, seed, setup,
    submit, submit_path, with_task,
};

const TASK_TITLE: &str = "Update the team handbook";

#[tokio::test]
async fn inbox_names_the_source_task_of_a_proposal_batch() {
    let (server, task, batch) = task_proposal_batch().await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let page = web_page(
        &server,
        &web,
        &namespace_path("/requests"),
        &[("view", "inbox")],
    )
    .await;
    let row = &page["items"][0];
    assert_eq!(row["id"], batch["requests"][0]["id"]);
    assert_eq!(row["target"], Value::Null);
    assert_eq!(row["task"]["task_id"], task["task_id"]);
    assert_eq!(row["task"]["title"], TASK_TITLE);
    server.stop().await;
}

#[tokio::test]
async fn inbox_detail_names_the_source_task_of_a_proposal_batch() {
    let (server, _, batch) = task_proposal_batch().await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let id = batch["requests"][0]["id"].as_str().unwrap();
    let detail_path = format!("{}/{id}", requests_path());
    let detail = web_page(&server, &web, &detail_path, &[("inbox", "true")]).await;
    assert_eq!(detail["task"]["title"], TASK_TITLE);
    let regular = web_page(&server, &web, &detail_path, &[]).await;
    assert_eq!(regular["task"].get("title"), None);
    server.stop().await;
}

async fn task_proposal_batch() -> (Server, Value, Value) {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Batch writer").await;
    let task = create_task(&server, &agent, "team", TASK_TITLE).await;
    let proposals = ["Onboarding", "Expenses"].map(|name| {
        let mut proposal = creation(name);
        proposal["rationale"] = json!("Update the handbook");
        proposal
    });
    let proposal = with_task(json!({"proposals": proposals}), &task);
    let submitted = request(&server, &agent, Method::POST, &submit_path(), proposal).await;
    assert_eq!(submitted.status(), StatusCode::CREATED);
    (server, task, submitted.json().await.unwrap())
}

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
    assert_eq!(target["version"], 1);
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
            vec![json!("approve_knowledge"), json!("decline_knowledge")]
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
        content["text"].as_str().is_some_and(|text| {
            text.starts_with("Arrived · tell your person") && text.contains("alice")
        })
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
        block["text"].as_str().is_some_and(|text| {
            text.starts_with("Arrived · tell your person") && text.contains("Answer X")
        })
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
    call(server, tokens, "start_task", args).await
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
    assert_file_detail_variants(&document["components"]["schemas"]);
    assert_waiting_schema_fields(&document["components"]["schemas"]);
    assert_join_and_proposal_schemas(&document);
}

fn assert_join_and_proposal_schemas(document: &Value) {
    for path in [
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve",
        "/v1/namespaces/{namespace}/requests/{request}/approve",
    ] {
        let schema = &document["paths"][path]["post"]["responses"]["202"]["content"]["application/json"]
            ["schema"];
        let wrapper = schema["allOf"].as_array().expect(path);
        let delivery_properties = wrapper[1]["properties"].as_object().expect(path);
        assert!(delivery_properties.contains_key("session_start"), "{path}");
        assert!(delivery_properties.contains_key("space_context"), "{path}");
        assert_eq!(
            wrapper[0]["$ref"], "#/components/schemas/WaitingApprovalResponse",
            "{path}"
        );
    }
    let schemas = &document["components"]["schemas"];
    for (schema, fields) in [
        ("ProposalWords", &["proposals"][..]),
        ("ProposalWordItem", &["id", "target", "difference"][..]),
        ("ProposalWordTarget", &["kind", "id", "key"][..]),
    ] {
        let required = required_schema_fields(schemas, schema);
        for field in fields {
            assert!(required.contains(&(*field).to_owned()), "{schema}.{field}");
        }
    }
    let words_refs = schemas["RequestWords"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["$ref"].as_str())
        .collect::<Vec<_>>();
    assert!(words_refs.contains(&"#/components/schemas/ApprovalWords"));
    assert!(words_refs.contains(&"#/components/schemas/ProposalWords"));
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
            "LiveFileDetailResponse",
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
        (
            "ErasedVersionResponse",
            &["number", "tombstone", "tombstone_code", "tombstone_values"][..],
        ),
    ] {
        let required = required_schema_fields(schemas, schema);
        for field in fields {
            assert!(required.contains(&(*field).to_owned()), "{schema}.{field}");
        }
    }
}

fn assert_file_detail_variants(schemas: &Value) {
    assert_eq!(
        schemas["FileDetailResponse"]["oneOf"],
        json!([
            { "$ref": "#/components/schemas/ErasedVersionResponse" },
            { "$ref": "#/components/schemas/LiveFileDetailResponse" }
        ])
    );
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

#[tokio::test]
async fn knowledge_proposal_carries_list_words_with_differences() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Diff writer").await;
    let prefix = (0..25)
        .map(|i| format!("pre{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let suffix = (0..25)
        .map(|i| format!("post{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let entry = body(
        request(
            &server,
            &owner,
            Method::POST,
            &knowledge_path(),
            json!({"path":"Guide","summary":"Summary","content":format!("{prefix} old {suffix}")}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let edit = json!({"proposals":[{"action":"change","target_key":entry["key"],"version":1,"content":format!("{prefix} new {suffix}"),"rationale":"Update word"}]});
    let first = body(
        request(&server, &agent, Method::POST, &submit_path(), edit).await,
        StatusCode::CREATED,
    )
    .await;
    let second_batch = json!({
        "proposals": [
            {"action": "create", "path": "notes/New", "summary": "Short note", "content": "Hello world", "rationale": "Add note"},
            {"action": "change", "target_key": entry["key"], "version": 1, "summary": "Updated [-summary-] \\ test", "rationale": "Clarify"}
        ]
    });
    let batch_resp = request(&server, &agent, Method::POST, &submit_path(), second_batch).await;
    assert_eq!(batch_resp.status(), StatusCode::CREATED);
    let batch = done_result(batch_resp.json::<Value>().await.unwrap())["requests"][0].clone();
    assert_proposal_list_words(
        &server,
        &owner,
        (&entry, &first, &batch),
        (&prefix, &suffix),
    )
    .await;
    server.stop().await;
}

async fn assert_proposal_list_words(
    server: &Server,
    owner: &Value,
    (entry, first, batch): (&Value, &Value, &Value),
    (prefix, suffix): (&str, &str),
) {
    let listed = list(server, owner, &requests_path()).await;
    let waiting = list_page(
        server,
        owner,
        &namespace_path("/requests"),
        &[("view", "waiting")],
    )
    .await;
    fn find_row<'a>(rows: &'a Value, id: &Value) -> &'a Value {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id)
            .unwrap()
    }
    for row in [
        find_row(&listed, &first["id"]),
        find_row(&waiting["items"], &first["id"]),
    ] {
        let words = &row["words"]["proposals"];
        assert_eq!(words.as_array().unwrap().len(), 1);
        assert_eq!(words[0]["id"], first["proposals"][0]["id"]);
        assert_eq!(
            words[0]["target"],
            json!({"kind": "entry", "id": entry["id"], "key": entry["key"], "short_link": entry["short_link"]})
        );
        let diff = words[0]["difference"].to_string();
        assert!(
            diff.contains("words unchanged)")
                && diff.contains("[-old-]")
                && diff.contains("{+new+}"),
            "{diff}"
        );
    }
    let batch_words = &find_row(&listed, &batch["id"])["words"]["proposals"];
    assert_eq!(batch_words.as_array().unwrap().len(), 2);
    assert!(
        batch_words[1]["difference"]
            .as_array()
            .unwrap()
            .contains(&json!("Summary: Updated \\[-summary\\-] \\\\ test")),
        "{batch_words}"
    );
    let single = read(server, owner, first["key"].as_str().unwrap()).await;
    assert_eq!(
        single["proposals"][0]["new_content"],
        format!("{prefix} new {suffix}")
    );
    assert_eq!(single["words"]["proposals"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn closed_knowledge_proposals_keep_historical_difference_after_entry_changes() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Diff writer").await;
    let entry = seed(&server, &owner, "Guide").await;
    let key = entry["key"].as_str().unwrap();
    let change = submit(&server, &agent, json!({"action":"change","target_key":key,"version":1,"content":"Updated","rationale":"Update"})).await;
    let delete = submit(
        &server,
        &agent,
        json!({"action":"delete","target_key":key,"version":1,"rationale":"Retire"}),
    )
    .await;
    let withdrawn = submit(&server, &agent, json!({"action":"change","target_key":key,"version":1,"content":"Withdrawn body","rationale":"Withdraw"})).await;
    for req in [&change, &delete] {
        reject(&server, &owner, req["key"].as_str().unwrap()).await;
    }
    let withdraw_path = format!("{}/withdraw", by_key(withdrawn["key"].as_str().unwrap()));
    body(
        request(&server, &agent, Method::POST, &withdraw_path, json!({})).await,
        StatusCode::OK,
    )
    .await;
    change_entry(
        &server,
        &owner,
        key,
        json!({"path":"Moved","content":"Updated"}),
    )
    .await;
    let listed = list(&server, &owner, &requests_path()).await;
    for (req, expected) in [
        (&change, json!(["[-Content-]{+Updated+}"])),
        (&delete, json!(["Removes Guide", "[-Content-]"])),
        (&withdrawn, json!(["[-Content-]{+Withdrawn body+}"])),
    ] {
        let single = read(&server, &owner, req["key"].as_str().unwrap()).await;
        let row = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == req["id"])
            .unwrap();
        assert_eq!(single["words"]["proposals"][0]["difference"], expected);
        assert_eq!(row["words"]["proposals"][0]["difference"], expected);
    }
    server.stop().await;
}

#[tokio::test]
async fn large_pure_proposals_give_whole_insert_and_delete_differences() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Large writer").await;
    let large = (0..1600)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let created = submit(
        &server,
        &agent,
        json!({"action":"create","path":"Large","summary":"Summary","content":large,"rationale":"Add large"}),
    )
    .await;
    assert_eq!(
        created["words"]["proposals"][0]["difference"]
            .as_array()
            .unwrap()
            .last()
            .unwrap(),
        &json!(format!("{{+{large}+}}"))
    );
    let entry = body(
        request(
            &server,
            &owner,
            Method::POST,
            &knowledge_path(),
            json!({"path":"Seeded large","summary":"Summary","content":large}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let appended = submit(
        &server,
        &agent,
        json!({"action":"change","target_key":entry["key"],"version":1,"content":format!("{large} tail1 tail2"),"rationale":"Append"}),
    )
    .await;
    assert_eq!(
        appended["words"]["proposals"][0]["difference"],
        json!(["(1596 words unchanged) word1596 word1597 word1598 word1599{+ tail1 tail2+}"])
    );
    let deleted = submit(
        &server,
        &agent,
        json!({"action":"delete","target_key":entry["key"],"version":1,"rationale":"Remove"}),
    )
    .await;
    assert_eq!(
        deleted["words"]["proposals"][0]["difference"],
        json!(["Removes Seeded large", format!("[-{large}-]")])
    );
    server.stop().await;
}

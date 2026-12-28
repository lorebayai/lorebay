use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, create_password_session_ok, knowledge_key,
    list, list_page, login, namespace_path, request, web_page,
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

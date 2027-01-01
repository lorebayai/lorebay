use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::helpers::*;
use crate::helpers::{
    Server, assert_problem, create_space, join_agent_in_namespace, list_page, login,
    namespace_path, request, two_people,
};
use crate::tasks::helpers::space_member;

#[tokio::test]
async fn knowledge_identification_keeps_foreign_namespace_entries_unreachable() {
    use crate::helpers::{
        DEVICE_A, authorize_for, call_error, create_password_session_ok, create_space,
    };
    use crate::tasks::helpers::create as create_task;

    let release = |config: &mut Value| config["release"]["personal_spaces"] = json!(true);
    let server = Server::executable_configured(None, release).await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let entries = namespace_entries(&server, &browser).await;
    let foreign = entries[1]["id"].as_str().unwrap();
    assert_foreign_knowledge_routes(&server, &alice, foreign).await;
    let pending = internal_record(&server, &browser, Method::POST, "/v1/namespaces/alice/spaces/boundary/knowledge/propose", json!({"proposals":[{"action":"create","path":"pending","summary":"Pending","content":"Pending"}]})).await;
    let request_id = pending["requests"][0]["id"].as_str().unwrap();
    for path in [
        format!("/v1/namespaces/team/requests/{request_id}"),
        "/v1/namespaces/alice/requests".to_owned(),
        "/v1/namespaces/alice/spaces/boundary/knowledge/health/reads".to_owned(),
        "/v1/namespaces/team/spaces/private/knowledge/health/history".to_owned(),
        "/v1/namespaces/team/spaces/boundary/knowledge/health/history".to_owned(),
        "/v1/namespaces/team/spaces/boundary/knowledge/a//b/move".to_owned(),
    ] {
        assert_problem(
            request(&server, &alice, Method::GET, &path, Value::Null).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    let agent = authorize_for(&server, &alice, "Boundary agent").await;
    assert_agent_hidden_entry_dispatch(&server, &alice, &agent).await;
    let task = create_task(&server, &agent, "boundary", "Foreign target").await;
    assert_eq!(
        call_error(
            &server,
            &agent,
            "get_knowledge",
            json!({"entry_id":foreign})
        )
        .await["code"],
        "not_found.generic"
    );
    assert_eq!(call_error(&server, &agent, "propose_knowledge", json!({"rationale":"Improve the guide","task_id":task["task_id"],"action":"change","version":1,"target_entry_id":foreign,"content":"Forbidden"})).await["code"], "not_found.generic");
    assert_eq!(
        without_health_fields(
            internal_record(
                &server,
                &browser,
                Method::GET,
                &format!("/v1/namespaces/alice/spaces/boundary/knowledge/{foreign}"),
                Value::Null
            )
            .await
        ),
        entries[1]
    );
    assert_foreign_left_path(&server, &alice, &browser).await;
    server.stop().await;
}

async fn assert_foreign_left_path(server: &Server, alice: &Value, browser: &Value) {
    let foreign_only = internal_record(
        server,
        browser,
        Method::POST,
        "/v1/namespaces/alice/spaces/boundary/knowledge",
        json!({"path":"alice-only/guide.md","summary":"Alice","content":"Alice"}),
    )
    .await;
    let moved_foreign = server
        .internal(
            Method::POST,
            "/v1/namespaces/alice/spaces/boundary/knowledge/alice-only/guide.md/move",
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({"version":foreign_only["version"],"to":"alice-only/moved.md"}))
        .send()
        .await
        .unwrap();
    assert_eq!(moved_foreign.status(), StatusCode::OK);
    for suffix in ["", "/history"] {
        assert_problem(
            request(
                server,
                alice,
                Method::GET,
                &format!(
                    "/v1/namespaces/team/spaces/boundary/knowledge/alice-only/guide.md{suffix}"
                ),
                Value::Null,
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

async fn internal_record(
    server: &Server,
    browser: &Value,
    method: Method,
    path: &str,
    input: Value,
) -> Value {
    let status = if method == Method::POST {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let is_read = method == Method::GET;
    let mut request = server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap());
    if !input.is_null() {
        request = request.json(&input);
    }
    let response = request.send().await.unwrap();
    if is_read {
        assert_eq!(response.status(), status);
        response.json().await.unwrap()
    } else {
        body(response, status).await
    }
}

async fn assert_agent_hidden_entry_dispatch(server: &Server, alice: &Value, agent: &Value) {
    let root = "/v1/namespaces/team/spaces/boundary/knowledge";
    let removed = body(
        request(
            server,
            alice,
            Method::POST,
            root,
            json!({"path":"removed-entry","summary":"Summary","content":"Content"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    body(
        request(
            server,
            alice,
            Method::DELETE,
            &format!("{root}/{}?version=1", removed["id"].as_str().unwrap()),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    body(
        request(
            server,
            alice,
            Method::POST,
            &format!("{root}/propose"),
            json!({"proposals":[{"action":"create","path":"proposed/entry","summary":"Summary","content":"Content"}]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let removed_path = format!("{root}/{}", removed["id"].as_str().unwrap());
    for method in [Method::POST, Method::PUT] {
        let response = request(server, agent, method, &removed_path, Value::Null).await;
        assert_problem(
            response,
            StatusCode::METHOD_NOT_ALLOWED,
            "validation.method_not_allowed",
        )
        .await;
    }
    let response = request(
        server,
        agent,
        Method::DELETE,
        &format!("{root}/proposed/entry/history?version=1"),
        Value::Null,
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
}

async fn namespace_entries(server: &Server, browser: &Value) -> Vec<Value> {
    let mut entries = Vec::new();
    for namespace in ["team", "alice"] {
        let spaces = format!("/v1/namespaces/{namespace}/spaces");
        internal_record(
            server,
            browser,
            Method::POST,
            &spaces,
            json!({"name":"Boundary"}),
        )
        .await;
        let root = format!("{spaces}/boundary/knowledge");
        let entry = internal_record(
            server,
            browser,
            Method::POST,
            &root,
            json!({"path":"pricing/guide.md","summary":namespace,"content":namespace}),
        )
        .await;
        assert_eq!(entry["key"], "K-1");
        for target in ["pricing/guide.md", "K-1"] {
            assert_eq!(
                without_health_fields(
                    internal_record(
                        server,
                        browser,
                        Method::GET,
                        &format!("{root}/{target}"),
                        Value::Null
                    )
                    .await
                ),
                entry
            );
        }
        entries.push(entry);
    }
    entries
}

async fn assert_foreign_knowledge_routes(server: &Server, alice: &Value, foreign: &str) {
    let root = "/v1/namespaces/team/spaces/boundary/knowledge";
    for (method, suffix, input) in [
        (Method::GET, "", Value::Null),
        (
            Method::PATCH,
            "",
            json!({"version":1,"content":"Forbidden"}),
        ),
        (Method::DELETE, "?version=1", Value::Null),
        (Method::GET, "/history", Value::Null),
        (Method::POST, "/restore", json!({"version":1,"from":1})),
        (Method::POST, "/move", json!({"version":1,"to":"forbidden"})),
    ] {
        assert_problem(
            request(
                server,
                alice,
                method,
                &format!("{root}/{foreign}{suffix}"),
                input,
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{root}/propose"),
            json!({"proposals":[{"action":"change","version":1,"target_key":foreign,"content":"Forbidden"}]}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn foreign_namespace_file_is_hidden_from_other_namespace() {
    use crate::helpers::{DEVICE_A, create_password_session_ok};

    let release = |c: &mut Value| c["release"]["personal_spaces"] = json!(true);
    let server = Server::executable_configured(None, release).await;
    let alice = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let tok = browser["access_token"].as_str().unwrap();
    let client = server.register_client("Personal files").await;
    let alice_id = server.namespace_id(Some(tok), "alice").await;
    for ns in ["team", "alice"] {
        internal_record(
            &server,
            &browser,
            Method::POST,
            &format!("/v1/namespaces/{ns}/spaces"),
            json!({"name":"Boundary"}),
        )
        .await;
    }
    let res = format!("{}/alice/{alice_id}", server.mcp_resource);
    let code = server.approve_code_for(&client, tok, Some(&res)).await;
    let agent = server
        .exchange_code(&client, &code)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let ns = ("alice", "boundary");
    join_agent_in_namespace(&server, &browser, &agent, ns, "Personal files").await;
    let root = "/v1/namespaces/alice/spaces/boundary";
    let task_r = request(
        &server,
        &agent,
        Method::POST,
        &format!("{root}/tasks"),
        json!({"title":"F"}),
    )
    .await;
    let task = body(task_r, StatusCode::CREATED).await;
    let upload = format!("{root}/tasks/{}/upload", task["task_id"].as_str().unwrap());
    let file_json =
        json!({"name":"p.txt","size":1,"description":"P","content":"x","encoding":"utf-8"});
    let file_r = request(&server, &agent, Method::POST, &upload, file_json).await;
    let file = body(file_r, StatusCode::CREATED).await;
    let foreign = format!(
        "/v1/namespaces/team/spaces/boundary/files/{}",
        file["id"].as_str().unwrap()
    );
    let denied = request(&server, &alice, Method::GET, &foreign, Value::Null).await;
    assert_problem(denied, StatusCode::NOT_FOUND, "not_found.generic").await;
    let own = internal_record(
        &server,
        &browser,
        Method::GET,
        &format!("{root}/files/F-1"),
        Value::Null,
    )
    .await;
    assert_eq!(own["id"], file["id"]);
    assert_eq!(own["kind"], "plain_text");
    server.stop().await;
}

#[tokio::test]
async fn left_path_opens_entry_history_and_versions_until_moved_back() {
    let (server, alice) = setup().await;
    let root = knowledge_path();
    let first = seed(&server, &alice, "orders/discounts").await;
    let moved = change(
        &server,
        &alice,
        &format!("{root}/orders/discounts"),
        json!({"path":"pricing/discounts"}),
    )
    .await;
    assert!(moved.get("moved_notice").is_none());
    let mut expected_moved = moved.clone();
    expected_moved["moved_notice"] = json!("This entry moved to pricing/discounts.");
    assert_eq!(
        without_health_fields(read(&server, &alice, &format!("{root}/orders/discounts")).await),
        expected_moved
    );
    let mut expected_r1 = first.clone();
    expected_r1["moved_notice"] = json!("This entry moved to pricing/discounts.");
    assert_eq!(
        read(&server, &alice, &format!("{root}/orders/discounts?r=1")).await,
        expected_r1
    );
    let history = list_page(
        &server,
        &alice,
        &format!("{root}/orders/discounts/history"),
        &[],
    )
    .await;
    assert_eq!(
        history,
        list_page(
            &server,
            &alice,
            &format!("{root}/pricing/discounts/history"),
            &[]
        )
        .await
    );
    assert_eq!(history["items"][0]["previous_path"], "orders/discounts");
    let renamed = change(
        &server,
        &alice,
        &format!("{root}/pricing/discounts"),
        json!({"name":"Partner discounts"}),
    )
    .await;
    assert_eq!(
        read(&server, &alice, &format!("{root}/pricing/discounts?r=1")).await,
        first
    );
    assert_eq!(
        without_health_fields(
            read(&server, &alice, &format!("{root}/pricing/discounts?r=3")).await
        ),
        renamed
    );
    assert_moved_back_clears_notice(&server, &alice, &root).await;
    server.stop().await;
}

async fn assert_moved_back_clears_notice(server: &Server, alice: &Value, root: &str) {
    assert!(
        read(server, alice, &format!("{root}/pricing/discounts"))
            .await
            .get("moved_notice")
            .is_none()
    );
    change(
        server,
        alice,
        &format!("{root}/pricing/discounts"),
        json!({"path":"orders/discounts"}),
    )
    .await;
    assert!(
        read(server, alice, &format!("{root}/orders/discounts"))
            .await
            .get("moved_notice")
            .is_none()
    );
}

#[tokio::test]
async fn left_path_stays_scoped_to_its_space() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let bob = login(&server, "bob").await;
    body(
        request(
            &server,
            &owner,
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":"Secret","visibility":"private"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let secret_root = namespace_path("/spaces/secret/knowledge");
    body(
        request(
            &server,
            &owner,
            Method::POST,
            &secret_root,
            json!({"path":"private-doc","summary":"S","content":"C"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    body(
        request(
            &server,
            &owner,
            Method::POST,
            &format!("{secret_root}/private-doc/move"),
            json!({"version":1,"to":"moved-doc"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    for suffix in ["", "/history"] {
        assert_problem(
            request(
                &server,
                &bob,
                Method::GET,
                &format!("{}/private-doc{suffix}", knowledge_path()),
                Value::Null,
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn writes_at_left_path_follow_moved_entry_and_respect_live_owner() {
    let (server, alice) = setup().await;
    let root = knowledge_path();
    let old = format!("{root}/old-note");
    seed(&server, &alice, "old-note").await;
    let moved = change(&server, &alice, &old, json!({"path":"new-note"})).await;
    assert_problem(
        request(
            &server,
            &alice,
            Method::PATCH,
            &old,
            json!({"version":1,"summary":"Stale"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.version_changed",
    )
    .await;
    let edited = body(
        request(
            &server,
            &alice,
            Method::PATCH,
            &old,
            json!({"version":moved["version"],"summary":"Edited via old"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(edited["id"], moved["id"]);
    assert_eq!(edited["path"], "new-note");
    assert_eq!(edited["version"], 3);
    assert!(edited.get("moved_notice").is_none());
    let removed = body(
        request(
            &server,
            &alice,
            Method::DELETE,
            &format!("{old}?version=3"),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(removed["id"], moved["id"]);
    assert_eq!(removed["state"], "removed");
    assert_live_owner_writes(&server, &alice, &old).await;
    server.stop().await;
}

async fn assert_live_owner_writes(server: &Server, alice: &Value, old: &str) {
    let live_owner = seed(server, alice, "old-note").await;
    let owner_edited = body(
        request(
            server,
            alice,
            Method::PATCH,
            old,
            json!({"version":1,"summary":"Live owner"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(owner_edited["id"], live_owner["id"]);
    assert_eq!(owner_edited["version"], 2);
    let owner_removed = body(
        request(
            server,
            alice,
            Method::DELETE,
            &format!("{old}?version=2"),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(owner_removed["id"], live_owner["id"]);
}

#[tokio::test]
async fn title_change_records_history_and_refuses_stale_version() {
    let (server, alice) = setup().await;
    let root = knowledge_path();
    let entry = format!("{root}/guides/rates");
    let first = seed(&server, &alice, "guides/rates").await;
    let named = change(&server, &alice, &entry, json!({"name":"Partner rates"})).await;
    assert_eq!(named["version"], 2);
    assert_eq!(named["name"], "Partner rates");
    let history = list_page(&server, &alice, &format!("{entry}/history"), &[]).await;
    assert_eq!(history["items"][0]["version"], 2);
    assert_eq!(history["items"][0]["previous_name"], first["name"]);
    assert_problem(
        request(
            &server,
            &alice,
            Method::PATCH,
            &entry,
            json!({"version":1,"summary":"Stale"}),
        )
        .await,
        StatusCode::CONFLICT,
        "knowledge.version_changed",
    )
    .await;
    server.stop().await;
}

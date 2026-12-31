use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::helpers::{
    ACCEPT_TYPES, DEVICE_A, NEWEST_VERSION, SESSION_HEADER, Server, TEST_USERNAME, VERSION_HEADER,
    assert_problem, create_password_session_ok, invoke, mcp_call, mcp_request, notify_initialized,
    request_body, two_people_with_personal_spaces,
};

mod tools;

#[tokio::test]
async fn call_mcp_fails_with_authorization_challenge_when_token_is_missing() {
    let server = Server::start().await;
    let mcp = server.mcp_path().await;
    for method in [Method::POST, Method::GET] {
        let response = server
            .client
            .request(method, format!("http://{}{mcp}", server.address))
            .header(VERSION_HEADER, "2024-11-05")
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
            .send()
            .await
            .unwrap();
        assert_challenge(response, &server).await;
    }
    for method in ["resources/list", "resources/read"] {
        assert_challenge(
            mcp_request(
                &server,
                method,
                NEWEST_VERSION,
                None,
                Some(REQUEST_CARD_URI),
            )
            .await,
            &server,
        )
        .await;
    }
    server.stop().await;
    assert_host_header_challenge().await;
}

async fn assert_host_header_challenge() {
    let server = Server::configured(|config| {
        config["bases"]["mcp"] = json!("http://127.0.0.2/mcp");
    })
    .await;
    let mcp = server.mcp_path().await;
    let response = server
        .client
        .post(format!("http://{}{mcp}", server.address))
        .header("host", "127.0.0.2")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let challenge = response.headers()["www-authenticate"].to_str().unwrap();
    assert_eq!(
        challenge,
        format!(
            "Bearer resource_metadata=\"http://127.0.0.2/.well-known/oauth-protected-resource{mcp}\""
        )
    );
    let metadata_url = challenge.split('"').nth(1).unwrap();
    let metadata_url = Url::parse(metadata_url).unwrap();
    let response = server
        .client
        .get(format!("http://{}{}", server.address, metadata_url.path()))
        .header("host", metadata_url.host_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"resource": format!("http://127.0.0.2{mcp}"), "authorization_servers":[format!("{}/api",server.public_url)], "bearer_methods_supported":["header"]})
    );
    assert_invalid_slug_not_found(&server).await;
    server.stop().await;
}

async fn assert_invalid_slug_not_found(server: &Server) {
    let team_id = server.team_id().await;
    let invalid_id_path = format!("/mcp/Bad_Slug/{team_id}");
    let invalid_id_meta = format!("/.well-known/oauth-protected-resource{invalid_id_path}");
    for (method, path) in [
        (Method::POST, "/mcp/Bad_Slug"),
        (
            Method::GET,
            "/.well-known/oauth-protected-resource/mcp/Bad_Slug",
        ),
        (Method::POST, invalid_id_path.as_str()),
        (Method::GET, invalid_id_meta.as_str()),
    ] {
        let response = server
            .client
            .request(method, format!("http://{}{path}", server.address))
            .header("host", "127.0.0.2")
            .send()
            .await
            .unwrap();
        let body = assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
        assert_eq!(
            body["detail"],
            "The path doesn't exist or you don't have access."
        );
        assert_eq!(body["exit_code"], 4);
    }
}

#[tokio::test]
async fn call_mcp_routes_by_id_with_any_valid_slug_and_refuses_other_ids() {
    let server = two_people_with_personal_spaces().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let team_id = server.team_id().await;
    let alice_id = server
        .namespace_id(Some(alice["access_token"].as_str().unwrap()), TEST_USERNAME)
        .await;
    let agent = server.authorize_agent("MCP agent").await;
    let token = agent.tokens["access_token"].as_str().unwrap();
    let post_list = |path: String| {
        server
            .client
            .post(format!("http://{}{path}", server.address))
            .bearer_auth(token)
            .header("accept", ACCEPT_TYPES)
            .header(VERSION_HEADER, NEWEST_VERSION)
            .header("mcp-method", "tools/list")
            .json(&request_body("tools/list", NEWEST_VERSION))
            .send()
    };
    for slug in ["team", TEST_USERNAME, "invented-slug"] {
        let response = post_list(format!("/mcp/{slug}/{team_id}")).await.unwrap();
        assert_tool_list(response).await;
    }
    let invented_id = Uuid::now_v7().to_string();
    for id in [alice_id.as_str(), invented_id.as_str()] {
        let path = format!("/mcp/team/{id}");
        let response = post_list(path.clone()).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()["www-authenticate"],
            format!(
                "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{path}\"",
                server.public_url.trim_end_matches('/')
            )
        );
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["detail"], "This tool is connected to Team only.");
    }
    server.stop().await;
}

#[tokio::test]
async fn read_resource_returns_listed_request_card() {
    let server = Server::start().await;
    let agent = server.authorize_agent("MCP agent").await;
    let token = agent.tokens["access_token"].as_str().unwrap();
    let listed = mcp_call(&server, "resources/list", NEWEST_VERSION, token).await;
    assert_eq!(listed.status(), StatusCode::OK);
    assert!(!listed.headers().contains_key(SESSION_HEADER));
    let body = listed.json::<Value>().await.unwrap();
    let resources = body["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0]["name"], "request-card");
    assert_eq!(resources[0]["title"], "Request card");
    assert_request_card_metadata(&resources[0]);
    let read = mcp_request(
        &server,
        "resources/read",
        NEWEST_VERSION,
        Some(token),
        Some(REQUEST_CARD_URI),
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    assert!(!read.headers().contains_key(SESSION_HEADER));
    let body = read.json::<Value>().await.unwrap();
    let contents = body["result"]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 1);
    assert_request_card_metadata(&contents[0]);
    let html = contents[0]["text"].as_str().unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("<body data-product-name=\"Lorebay\""));
    assert!(html.contains("font-src https://assets.claude.ai"));
    assert!(html.contains("const targetTitle = text(target?.title);"));
    assert!(html.contains("targetTitle !== taskKey"));
    server.stop().await;
}

#[tokio::test]
async fn read_resource_fails_when_uri_is_unknown() {
    let server = Server::start().await;
    let agent = server.authorize_agent("MCP agent").await;
    let token = agent.tokens["access_token"].as_str().unwrap();
    for (version, code) in [(NEWEST_VERSION, -32602), ("2025-11-25", -32002)] {
        let unknown = mcp_request(
            &server,
            "resources/read",
            version,
            Some(token),
            Some("ui://requests/unknown.html"),
        )
        .await;
        let body = unknown.json::<Value>().await.unwrap();
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["message"], "Resource not found");
        assert!(body.get("result").is_none());
    }
    server.stop().await;
}

#[tokio::test]
async fn initialize_moves_codex_with_forms_to_newest_version() {
    let server = Server::start().await;
    let agent = server.authorize_agent("MCP agent").await;
    let token = agent.tokens["access_token"].as_str().unwrap();
    let response = post_initialize(
        &server,
        token,
        "2025-06-18",
        json!({"name":"codex-mcp-client", "title":"Codex", "version":"0.180.0"}),
        json!({"elicitation":{"form":{}, "url":{}}}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.headers().contains_key(SESSION_HEADER));
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["result"]["protocolVersion"], NEWEST_VERSION);
    assert!(body["result"].get("instructions").is_none());
    notify_initialized(&server, NEWEST_VERSION, token).await;
    let result = invoke(
        &server,
        &agent.tokens,
        "get_session_start",
        json!({}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    let introduction = result["content"][0]["text"].as_str().unwrap();
    assert!(introduction.starts_with("In each new chat,"));
    let forms = json!({"elicitation":{"form":{}}});
    for (name, version, protocol, capabilities) in [
        ("claude-code", "1.0.0", "2025-11-25", forms.clone()),
        ("codex-mcp-client", "0.179.9", "2025-06-18", forms),
        (
            "codex-mcp-client",
            "0.180.0",
            "2025-06-18",
            json!({"elicitation":{"url":{}}}),
        ),
    ] {
        let response = post_initialize(
            &server,
            token,
            protocol,
            json!({"name":name, "version":version}),
            capabilities,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!response.headers().contains_key(SESSION_HEADER));
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["result"]["protocolVersion"], protocol);
        assert_eq!(body["result"]["instructions"], introduction);
    }
    server.stop().await;
}

async fn post_initialize(
    server: &Server,
    token: &str,
    version: &str,
    client_info: Value,
    capabilities: Value,
) -> Response {
    server
        .client
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(token)
        .header("accept", ACCEPT_TYPES)
        .json(
            &json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
                "protocolVersion":version, "capabilities":capabilities, "clientInfo":client_info
            }}),
        )
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn session_start_opens_with_introduction_without_handshake() {
    let web = format!("https://{}.com", "a".repeat(52));
    assert_eq!(web.chars().count(), 64);
    let server = Server::configured(|config| config["bases"]["web"] = json!(web)).await;
    let agent = server.authorize_agent("MCP agent").await;
    let response = server.client.post(format!("http://{}{}", server.address, server.mcp_path().await))
        .bearer_auth(agent.tokens["access_token"].as_str().unwrap()).header("accept", ACCEPT_TYPES)
        .json(&json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
            "protocolVersion":"2025-11-25", "capabilities":{}, "clientInfo":{"name":"integration", "version":"1"}
        }})).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let initialized: Value = response.json().await.unwrap();
    let introduction = initialized["result"]["instructions"].as_str().unwrap();
    assert!(introduction.chars().count() <= 4096);
    assert!(
        introduction
            .chars()
            .take(512)
            .collect::<String>()
            .contains("Only a decision Lorebay records counts as approval.")
    );
    assert!(introduction.contains(&format!("For a colleague to connect their own tool, give them My agents: {web}/agents?namespace=<organization>.")));
    for _ in 0..2 {
        let result = invoke(
            &server,
            &agent.tokens,
            "get_session_start",
            json!({}),
            NEWEST_VERSION,
        )
        .await;
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(result["content"][0]["text"], introduction);
        assert!(result["structuredContent"]["agent"].is_object());
    }
    let refused = invoke(
        &server,
        &agent.tokens,
        "get_session_start",
        json!({"agent_id": "missing-agent"}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["structuredContent"]["code"], "not_found.generic");
    assert!(!refused.to_string().contains(introduction), "{refused}");
    assert_eq!(
        serde_json::from_str::<Value>(refused["content"][0]["text"].as_str().unwrap()).unwrap(),
        refused["structuredContent"]
    );
    server.stop().await;
}

#[tokio::test]
async fn call_mcp_fails_when_origin_differs_from_mcp_base() {
    let server = Server::configured(|config| {
        config["bases"]["mcp"] = json!("https://127.0.0.2/mcp");
    })
    .await;
    let agent = server.authorize_agent("MCP agent").await;
    let token = agent.tokens["access_token"].as_str().unwrap();
    let origin = format!("http://{}", server.address);
    for (origin, expected) in [
        ("https://127.0.0.2", StatusCode::OK),
        (origin.as_str(), StatusCode::FORBIDDEN),
        ("https://untrusted.invalid", StatusCode::FORBIDDEN),
        ("null", StatusCode::FORBIDDEN),
        ("http://127.0.0.1:1", StatusCode::FORBIDDEN),
        ("https://127.0.0.1", StatusCode::FORBIDDEN),
    ] {
        let response = server
            .client
            .post(format!(
                "http://{}{}",
                server.address,
                server.mcp_path().await
            ))
            .header("host", "127.0.0.2:443")
            .bearer_auth(token)
            .header("origin", origin)
            .header("accept", ACCEPT_TYPES)
            .header(VERSION_HEADER, NEWEST_VERSION)
            .header("mcp-method", "tools/list")
            .json(&request_body("tools/list", NEWEST_VERSION))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        if expected == StatusCode::OK {
            assert_tool_list(response).await;
        }
    }
    server.stop().await;
}

const REQUEST_CARD_URI: &str = "ui://requests/request-card.html";

async fn assert_challenge(response: Response, server: &Server) {
    let mcp = server.mcp_path().await;
    assert_challenge_at(response, server, &mcp).await;
}

async fn assert_challenge_at(response: Response, server: &Server, mcp: &str) {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{mcp}\"",
            server.public_url.trim_end_matches('/'),
        )
    );
    assert!(!response.headers().contains_key(SESSION_HEADER));
    let metadata = server
        .get(&format!("/.well-known/oauth-protected-resource{mcp}"))
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        metadata["authorization_servers"],
        json!([format!("{}/api", server.public_url.trim_end_matches('/'))])
    );
    assert_eq!(
        metadata["resource"],
        format!("{}{mcp}", server.public_url.trim_end_matches('/'))
    );
}

async fn assert_tool_list(response: Response) {
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    let tools = body["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "list_spaces"));
}

fn assert_request_card_metadata(resource: &Value) {
    assert_eq!(resource["uri"], REQUEST_CARD_URI);
    assert_eq!(resource["mimeType"], "text/html;profile=mcp-app");
    assert_eq!(
        resource["_meta"]["ui"],
        json!({
            "prefersBorder": false,
            "csp": {"resourceDomains": ["https://assets.claude.ai"]}
        })
    );
}

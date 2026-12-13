use reqwest::{Response, StatusCode};
use serde_json::{Value, json};

use super::{Server, mcp_path};

pub const NEWEST_VERSION: &str = "2026-07-28";
pub const VERSION_HEADER: &str = "mcp-protocol-version";
pub const SESSION_HEADER: &str = "mcp-session-id";
pub const ACCEPT_TYPES: &str = "application/json, text/event-stream";

pub fn request_body(method: &str, version: &str) -> Value {
    let params = if version == NEWEST_VERSION {
        json!({"_meta": {
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientInfo": {"name": "integration", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {}
        }})
    } else {
        json!({})
    };
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

pub async fn mcp_call(server: &Server, method: &str, version: &str, token: &str) -> Response {
    mcp_request(server, method, version, Some(token), None).await
}

pub async fn mcp_request(
    server: &Server,
    method: &str,
    version: &str,
    token: Option<&str>,
    uri: Option<&str>,
) -> Response {
    let mut body = request_body(method, version);
    let mut request = server
        .client
        .post(format!("http://{}{}", server.address, mcp_path()))
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, version)
        .header("mcp-method", method);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if method == "resources/read"
        && let Some(uri) = uri
    {
        body["params"]["uri"] = json!(uri);
        request = request.header("mcp-name", uri);
    }
    request.json(&body).send().await.unwrap()
}

pub async fn notify_initialized(server: &Server, version: &str, token: &str) {
    let response = server
        .client
        .post(format!("http://{}{}", server.address, mcp_path()))
        .bearer_auth(token)
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, version)
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(!response.headers().contains_key(SESSION_HEADER));
}

pub async fn call(server: &Server, tokens: &Value, name: &str, arguments: Value) -> Value {
    call_version(server, tokens, name, arguments, NEWEST_VERSION).await
}

pub async fn call_version(
    server: &Server,
    tokens: &Value,
    name: &str,
    arguments: Value,
    version: &str,
) -> Value {
    let result = invoke(server, tokens, name, arguments, version).await;
    assert_eq!(result["isError"], false, "{result}");
    result["structuredContent"].clone()
}

pub async fn call_error(server: &Server, tokens: &Value, name: &str, arguments: Value) -> Value {
    let result = invoke(server, tokens, name, arguments, NEWEST_VERSION).await;
    assert_eq!(result["isError"], true, "{result}");
    result["structuredContent"].clone()
}

pub async fn invoke(
    server: &Server,
    tokens: &Value,
    name: &str,
    arguments: Value,
    version: &str,
) -> Value {
    invoke_at((server, &mcp_path()), tokens, name, arguments, version).await
}

pub async fn invoke_at(
    (server, path): (&Server, &str),
    tokens: &Value,
    name: &str,
    arguments: Value,
    version: &str,
) -> Value {
    let mut body = request_body("tools/call", version);
    body["params"]["name"] = json!(name);
    body["params"]["arguments"] = arguments;
    let response = server
        .client
        .post(format!("http://{}{}", server.address, path))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, version)
        .header("mcp-method", "tools/call")
        .header("mcp-name", name)
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    assert!(!response.headers().contains_key(SESSION_HEADER));
    let text = response.text().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    assert!(body.get("error").is_none(), "{body}");
    let result = &body["result"];
    let text_record = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|block| {
            block["text"]
                .as_str()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
        })
        .unwrap();
    let structured_record = result["structuredContent"].clone();
    if result["isError"] == false
        && matches!(name, "create_request" | "get_request" | "revise_request")
    {
        assert!(structured_record["space"].is_object());
    }
    assert_eq!(text_record, structured_record);
    if version == NEWEST_VERSION {
        assert_eq!(result["resultType"], "complete");
    } else {
        assert!(result.get("resultType").is_none());
    }
    result.clone()
}

pub async fn initialize(server: &Server, tokens: &Value, version: &str) {
    let response = server.client.post(format!("http://{}{}", server.address, mcp_path()))
        .bearer_auth(tokens["access_token"].as_str().unwrap()).header("accept", ACCEPT_TYPES)
        .json(&json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
            "protocolVersion":version, "capabilities":{}, "clientInfo":{"name":"integration", "version":"1"}
        }})).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.headers().contains_key(SESSION_HEADER));
    assert_eq!(
        response.json::<Value>().await.unwrap()["result"]["protocolVersion"],
        version
    );
    notify_initialized(server, version, tokens["access_token"].as_str().unwrap()).await;
}

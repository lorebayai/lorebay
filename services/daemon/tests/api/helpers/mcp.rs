use reqwest::{Response, StatusCode};
use serde_json::{Value, json};

use super::Server;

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
    let path = server.mcp_path().await;
    mcp_request_at((server, &path), method, version, token, uri).await
}

pub async fn mcp_request_at(
    (server, path): (&Server, &str),
    method: &str,
    version: &str,
    token: Option<&str>,
    uri: Option<&str>,
) -> Response {
    let mut body = request_body(method, version);
    let mut request = server
        .client
        .post(format!("http://{}{path}", server.address))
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
        .post(format!(
            "http://{}{}",
            server.address,
            server.mcp_path().await
        ))
        .bearer_auth(token)
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, version)
        .header("mcp-method", "notifications/initialized")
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
    let error = &result["structuredContent"];
    assert!(error["detail"].is_string(), "{error}");
    assert!(error.get("message").is_none(), "{error}");
    assert!(error.get("exit_code").is_none(), "{error}");
    let code = error["code"].as_str().unwrap();
    assert!(!code.starts_with("request.invalid_"), "{error}");
    assert!(
        !code.ends_with(".not_found") && !code.ends_with("_not_found"),
        "{error}"
    );
    error.clone()
}

pub async fn invoke(
    server: &Server,
    tokens: &Value,
    name: &str,
    arguments: Value,
    version: &str,
) -> Value {
    invoke_at(
        (server, &server.mcp_path().await),
        tokens,
        name,
        arguments,
        version,
    )
    .await
}

pub async fn invoke_at(
    location: (&Server, &str),
    tokens: &Value,
    name: &str,
    arguments: Value,
    version: &str,
) -> Value {
    invoke_request(
        location,
        tokens,
        name,
        arguments,
        (version, request_body("tools/call", version)),
    )
    .await
}

pub async fn read_request_card(server: &Server, tokens: &Value, arguments: Value) -> Value {
    let version = NEWEST_VERSION;
    let mut body = request_body("tools/call", version);
    body["params"]["_meta"]["lorebay/request-card-read"] = json!(true);
    let result = invoke_request(
        (server, &server.mcp_path().await),
        tokens,
        "get_request",
        arguments,
        (version, body),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    result["structuredContent"].clone()
}

async fn invoke_request(
    (server, path): (&Server, &str),
    tokens: &Value,
    name: &str,
    arguments: Value,
    (version, mut body): (&str, Value),
) -> Value {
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
    let content = result["content"].as_array().unwrap();
    let (json_index, mut text_record) = content
        .iter()
        .enumerate()
        .find_map(|(index, block)| {
            block["text"]
                .as_str()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .map(|record| (index, record))
        })
        .unwrap();
    let mut structured_record = result["structuredContent"].clone();
    assert_attached_delivery(
        result,
        (content, json_index),
        (&mut text_record, &mut structured_record),
    );
    if result["isError"] == false {
        assert_request_spaces(name, &structured_record);
    }
    assert_eq!(text_record, structured_record);
    if version == NEWEST_VERSION {
        assert_eq!(result["resultType"], "complete");
    } else {
        assert!(result.get("resultType").is_none());
    }
    result.clone()
}

fn assert_request_spaces(name: &str, structured_record: &Value) {
    let target = &structured_record["target"];
    let archive_receipt = structured_record["space"].is_null()
        && structured_record["resolution"]["decision"] == "approve_request"
        && target["kind"] == "space"
        && target["id"].is_string()
        && target.get("title").is_none();
    let full_request =
        name == "get_request" && !structured_record["address"].is_string() && !archive_receipt;
    let full_write = matches!(name, "propose_knowledge" | "revise_request")
        && structured_record.get("id").is_some();
    if full_write || full_request {
        assert!(structured_record["space"].is_object());
    }
    if name == "list_requests" {
        for item in structured_record["items"].as_array().unwrap() {
            if item["address"].is_string() {
                continue;
            }
            for field in ["id", "slug", "name"] {
                assert!(item["space"][field].is_string(), "{item}");
            }
        }
    }
}

fn assert_attached_delivery(
    result: &Value,
    (content, json_index): (&[Value], usize),
    (text_record, structured_record): (&mut Value, &mut Value),
) {
    let attached = ["session_start", "space_context"]
        .into_iter()
        .find_map(|field| {
            let from_text = text_record.as_object_mut()?.remove(field);
            let from_structured = structured_record.as_object_mut()?.remove(field);
            (from_text.is_none() && from_structured.is_some()).then_some(from_structured)?
        });
    let Some(delivery) = attached else {
        return;
    };
    let expected_text = delivery["text"].as_str().unwrap();
    let arrived_index = content.iter().position(|block| {
        block["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Arrived · tell your person"))
    });
    let matches: Vec<_> = content
        .iter()
        .enumerate()
        .filter(|(_, block)| block["text"].as_str() == Some(expected_text))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(matches.len(), 1, "{result}");
    assert!(matches[0] > json_index, "{result}");
    if let Some(arrived_index) = arrived_index {
        assert!(matches[0] < arrived_index, "{result}");
    }
}

pub async fn initialize(server: &Server, tokens: &Value, version: &str) {
    let response = server.client.post(format!("http://{}{}", server.address, server.mcp_path().await))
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

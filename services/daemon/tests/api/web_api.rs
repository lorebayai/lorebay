use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, api};

#[tokio::test]
async fn call_web_api_fails_with_not_found_when_path_is_unknown() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let token = person["access_token"].as_str();
    let expected = json!({
        "type": "about:blank", "title": "Not found", "status": 404,
        "code": "not_found.generic",
        "detail": "The path doesn't exist or you don't have access.", "exit_code": 4
    });
    for path in [
        &api("/unknown"),
        &api("/agents/unknown/extra"),
        &api(""),
        "/unknown",
    ] {
        for response in [
            server.get(path).await,
            server.json(Method::DELETE, path, Value::Null, token).await,
        ] {
            if path == api("") {
                assert_eq!(response.url().path(), "/api/v1");
            }
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(
                response.headers()["content-type"],
                "application/problem+json"
            );
            assert_eq!(response.json::<Value>().await.unwrap(), expected);
        }
    }
    server.stop().await;
}

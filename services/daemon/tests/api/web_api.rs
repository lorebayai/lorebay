use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, api};

#[tokio::test]
async fn call_web_api_fails_with_not_found_when_path_is_unknown() {
    let server = Server::configured(|config| {
        config.as_object_mut().unwrap().remove("web_process_url");
    })
    .await;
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
    let oversized = server
        .client
        .post(format!("http://{}/unknown", server.address))
        .body(vec![b'x'; 2 * 1024 * 1024 + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        oversized.headers()["content-type"],
        "application/problem+json"
    );
    let oversized_body = oversized.json::<Value>().await.unwrap();
    assert_eq!(oversized_body["type"], "about:blank");
    assert_eq!(oversized_body["code"], "validation.payload_too_large");
    assert_eq!(oversized_body["exit_code"], 2);
    assert!(oversized_body["detail"].as_str().unwrap().contains("2 MiB"));
    server.stop().await;
}

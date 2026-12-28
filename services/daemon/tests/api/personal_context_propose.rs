use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::accounts::device_sign_in::{codes, exchange};
use crate::helpers::{DEVICE_A, Server, assert_problem, create_password_session_ok, create_space};
use crate::personal_context::{assert_private, pc_path};

fn propose_path() -> String {
    format!("{}/propose", pc_path())
}

async fn send_pc(server: &Server, tokens: &Value, method: Method, body: Value) -> Response {
    let req = server
        .internal(method, &pc_path(), "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    assert_private(req.send().await.unwrap())
}

async fn propose_internal(
    server: &Server,
    tokens: &Value,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut req = server
        .internal(Method::POST, &propose_path(), "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    assert_private(req.send().await.unwrap())
}

async fn send_public(
    server: &Server,
    tokens: &Value,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut req = server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    assert_private(req.send().await.unwrap())
}

async fn save_pc(server: &Server, tokens: &Value, text: &str) -> String {
    let init: Value = send_pc(server, tokens, Method::GET, Value::Null)
        .await
        .json()
        .await
        .unwrap();
    let saved: Value = send_pc(
        server,
        tokens,
        Method::POST,
        json!({"revision": init["revision"], "text": text}),
    )
    .await
    .json()
    .await
    .unwrap();
    saved["revision"].as_str().unwrap().to_owned()
}

async fn cli_token(server: &Server) -> Value {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let pending = codes(server).await;
    let code = pending["user_code"].as_str().unwrap();
    let ok = server
        .internal(
            Method::POST,
            &format!("/v1/me/device-requests/{code}"),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({"decision": "confirm", "namespace": "team"}))
        .send()
        .await
        .unwrap();
    assert!(ok.status().is_success());
    exchange(server, "lorebay-cli", &pending)
        .await
        .json()
        .await
        .unwrap()
}

#[tokio::test]
async fn propose_personal_context_preview_on_public_and_internal() {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let cli = cli_token(&server).await;
    let rev = save_pc(&server, &owner, "Line 1\nLine 2").await;
    let body = json!({
        "revision": rev, "first_line": 1, "last_line": 2,
        "path": "guides/team-notes", "summary": "Share <!-- h -->notes", "confirm": false
    });
    for resp in [
        propose_internal(&server, &owner, &[], body.clone()).await,
        send_public(&server, &cli, &propose_path(), &[], body).await,
    ] {
        let p = assert_problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
        assert!(p.get("removed").is_none());
        assert_eq!(p["preview"][0]["body"], "Line 1\nLine 2");
        assert_eq!(p["preview"][0]["name"], "Team notes");
        assert_eq!(p["preview"][0]["summary"], "Share notes");
        assert_eq!(p["preview"][0]["removed"][0]["field"], "summary");
        assert_eq!(
            p["preview"][0]["audience"],
            "Your party and people who can decide the change can review it when you send it. Everyone in Team can read it after approval."
        );
    }
}

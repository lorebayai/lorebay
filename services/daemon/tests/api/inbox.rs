use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, TEST_PASSWORD, TEST_USERNAME, assert_problem};

#[tokio::test]
async fn get_inbox_counts_answers_browser_session() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["release"]["inbox"] = json!(true);
        },
    )
    .await;
    let device = URL_SAFE_NO_PAD.encode([1_u8; 32]);
    let mut sessions = Vec::new();
    for username in [TEST_USERNAME, "bob"] {
        let body = json!({"method": "password", "login": username, "password": TEST_PASSWORD});
        let response = server
            .create_session("127.0.0.1", Some(&device), None, body)
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        sessions.push(response.json::<Value>().await.unwrap());
    }
    let access = sessions[0]["access_token"].as_str().unwrap();
    for namespace in ["team", TEST_USERNAME] {
        let response = server
            .internal(
                Method::GET,
                &format!("/v1/namespaces/{namespace}/inbox/counts"),
                "127.0.0.1",
            )
            .bearer_auth(access)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"unread": 0})
        );
    }
    let bob = sessions[1]["access_token"].as_str().unwrap();
    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(document["paths"]["/v1/namespaces/{namespace}/inbox/counts"]["get"].is_object());
    assert_inbox_caller_boundaries(&server, access, bob).await;
    assert_inbox_release_gate(server, access).await;
}

async fn assert_inbox_caller_boundaries(server: &Server, access: &str, bob: &str) {
    let path = "/api/v1/namespaces/team/inbox/counts";
    assert_problem(
        server
            .json(Method::GET, path, Value::Null, Some(access))
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let response = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{TEST_USERNAME}/inbox/counts"),
            "127.0.0.1",
        )
        .bearer_auth(bob)
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_inbox_nonbrowser_callers(server).await;
}

async fn assert_inbox_nonbrowser_callers(server: &Server) {
    let cli = server.tokens().await;
    let agent = server.authorize_agent("counts-agent").await;
    for (tokens, code) in [
        (cli, "caller.browser_only"),
        (agent.tokens, "caller.person_only"),
    ] {
        let access = tokens["access_token"].as_str().unwrap();
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(access)
            .send()
            .await
            .unwrap();
        let problem = assert_problem(response, StatusCode::FORBIDDEN, code).await;
        if code == "caller.browser_only" {
            assert_eq!(
                problem["detail"],
                format!(
                    "This runs only in a browser signed in to {}.",
                    server.public_url
                )
            );
        }
        let response = server
            .json(
                Method::GET,
                "/api/v1/namespaces/team/inbox/counts",
                Value::Null,
                Some(access),
            )
            .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

async fn assert_inbox_release_gate(server: Server, access: &str) {
    let server = Server::restart(server.stop().await).await;
    for (bearer, status, code) in [
        (
            access,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        ),
        ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
    ] {
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(bearer)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let problem = response.json::<Value>().await.unwrap();
        assert_eq!(problem["code"], code);
        if status == StatusCode::NOT_IMPLEMENTED {
            assert_eq!(problem["exit_code"], 7);
        }
    }
    server.stop().await;
}

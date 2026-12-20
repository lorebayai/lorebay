use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, assert_problem};

#[tokio::test]
async fn database_accounts_are_the_store_without_a_users_file() {
    for (policy, expected) in [
        ("invite_only", "invite_only"),
        ("open", "invite_only"),
        ("closed", "closed"),
    ] {
        let server = start(policy).await;
        let capabilities = capabilities(&server).await;
        assert_eq!(
            capabilities["account"],
            json!(["password", "email_verified", "username_change"])
        );
        assert_eq!(capabilities["sign_up"], expected);
        assert_eq!(
            capabilities["flow_modes"],
            json!({
                "sign_up": "run",
                "session_token": "run",
                "recovery": null,
                "email_change": null,
                "social_sign_in": null
            })
        );
        assert_eq!(
            capabilities["sign_in_methods"],
            json!({"password":true,"device_code":true,"email_link":false,"oidc":[]})
        );
        server.stop().await;
    }
}

#[tokio::test]
async fn recovery_needs_an_email_notifier() {
    let server = start("invite_only").await;
    let capabilities = capabilities(&server).await;
    assert_eq!(capabilities["notifier_channels"], json!([]));
    for flow in ["recovery", "email_change"] {
        assert!(
            !capabilities["account"]
                .as_array()
                .unwrap()
                .contains(&json!(flow))
        );
        assert!(capabilities["flow_modes"][flow].is_null());
    }
    for path in ["/v1/me/recovery-links", "/v1/me/account/confirmation-links"] {
        let response = server
            .internal(Method::POST, path, "127.0.0.1")
            .json(&json!({"email":"alice@example.com"}))
            .send()
            .await
            .unwrap();
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    server.stop().await;
}

async fn start(policy: &str) -> Server {
    Server::configured(|config| {
        config.as_object_mut().unwrap().remove("users_file");
        config["server_admins"] = json!([]);
        config["identity"]["sign_up"] = json!(policy);
    })
    .await
}

async fn capabilities(server: &Server) -> Value {
    let response = server
        .internal(Method::GET, "/v1/discovery", "127.0.0.1")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    body["capabilities"].clone()
}

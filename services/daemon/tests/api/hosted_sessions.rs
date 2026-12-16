use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::helpers::server::TestIssuer;
use crate::helpers::{Server, assert_problem};

const UNVERIFIED: &str = "sign_up.provider_email_unverified";

#[tokio::test]
async fn hosted_session_accepts_unclaimed_email_when_issuer_vouches() {
    let vouching = TestIssuer::start().await;
    let other = TestIssuer::start().await;
    let server = serve("open", &[&vouching, &other]).await;

    let unclaimed = json!({"email":"carol@example.com"});
    let first = server.hosted_profile(&vouching.sign(&unclaimed)).await;
    let account = first["id"].as_str().filter(|id| !id.is_empty()).unwrap();
    let second = server.hosted_profile(&vouching.sign(&unclaimed)).await;
    assert_eq!(second["id"], account);

    let null_claim = json!({"email":"carol@example.com", "email_verified":null});
    assert_no_link(&server, &vouching.sign(&null_claim), UNVERIFIED).await;

    let unvouched = other.sign(&json!({"email":"dave@example.com"}));
    let refused = server.create_hosted_session(&unvouched).await;
    assert_problem(refused, StatusCode::FORBIDDEN, UNVERIFIED).await;

    server.stop().await;
    vouching.guard.finish().await.unwrap();
    other.guard.finish().await.unwrap();
}

#[tokio::test]
async fn hosted_session_refuses_unproven_email_when_issuer_vouches() {
    let vouching = TestIssuer::start().await;
    let server = serve("invite_only", &[&vouching]).await;

    let denied = json!({"email":"carol@example.com", "email_verified":false});
    for (claims, code) in [
        (denied, UNVERIFIED),
        (json!({}), UNVERIFIED),
        (json!({"email":"dave@example.com"}), "sign_up.not_allowed"),
    ] {
        assert_no_link(&server, &vouching.sign(&claims), code).await;
    }

    server.stop().await;
    vouching.guard.finish().await.unwrap();
}

async fn serve(sign_up: &str, issuers: &[&TestIssuer]) -> Server {
    let mut issuers: Vec<Value> = issuers.iter().map(|issuer| issuer.settings()).collect();
    issuers[0]["emails_verified"] = json!(true);
    Server::configured(|config| {
        config["identity"]["sign_up"] = json!(sign_up);
        config["identity"]["issuers"] = json!(issuers);
    })
    .await
}

async fn assert_no_link(server: &Server, bearer: &str, code: &str) {
    // A linked identity signs in whatever its claims say, so the replay detects a link the refusal left.
    for _ in 0..2 {
        let refused = server.create_hosted_session(bearer).await;
        assert_problem(refused, StatusCode::FORBIDDEN, code).await;
    }
}

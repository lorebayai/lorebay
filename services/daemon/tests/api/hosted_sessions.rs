use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::helpers::server::TestIssuer;
use crate::helpers::{Server, assert_problem};

const SHARED_EMAIL: &str = "carol@example.com";
const UNVERIFIED: &str = "sign_up.provider_email_unverified";

#[tokio::test]
async fn hosted_session_accepts_unclaimed_email_when_issuer_vouches() {
    let vouching = TestIssuer::start().await.unwrap();
    let other = TestIssuer::start().await.unwrap();
    let server = serve("open", &[&vouching, &other]).await;

    let unclaimed = json!({"email":SHARED_EMAIL});
    let bearer = vouching.sign(&unclaimed).unwrap();
    let first = server.hosted_profile(&bearer).await.unwrap();
    let account = first["id"].as_str().filter(|id| !id.is_empty()).unwrap();
    let bearer = vouching.sign(&unclaimed).unwrap();
    let second = server.hosted_profile(&bearer).await.unwrap();
    assert_eq!(second["id"], account);

    let null_claim = json!({"email":SHARED_EMAIL, "email_verified":null});
    let bearer = vouching.sign(&null_claim).unwrap();
    assert_no_link(&server, &bearer, UNVERIFIED).await;

    let bearer = other.sign(&json!({"email":"dave@example.com"})).unwrap();
    let refused = server.create_hosted_session(&bearer).await.unwrap();
    assert_problem(refused, StatusCode::FORBIDDEN, UNVERIFIED).await;

    server.stop().await;
    vouching.guard.finish().await.unwrap();
    other.guard.finish().await.unwrap();
}

#[tokio::test]
async fn hosted_session_refuses_unproven_email_when_issuer_vouches() {
    let vouching = TestIssuer::start().await.unwrap();
    let server = serve("invite_only", &[&vouching]).await;

    let denied = json!({"email":"erin@example.com", "email_verified":false});
    for (claims, code) in [
        (denied, UNVERIFIED),
        (json!({}), UNVERIFIED),
        (json!({"email":"dave@example.com"}), "sign_up.not_allowed"),
    ] {
        let bearer = vouching.sign(&claims).unwrap();
        assert_no_link(&server, &bearer, code).await;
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
        let refused = server.create_hosted_session(bearer).await.unwrap();
        assert_problem(refused, StatusCode::FORBIDDEN, code).await;
    }
}

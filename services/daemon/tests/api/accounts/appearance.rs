use std::net::IpAddr;

use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait as _, ExprTrait as _};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_for, create_password_session_ok,
    two_people,
};
use crate::live::events;

const DEVICE_B: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI";

async fn get_appearance(server: &Server, tokens: &Value) -> Response {
    server
        .internal(Method::GET, "/v1/me/appearance", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

async fn patch_appearance(
    server: &Server,
    tokens: &Value,
    body: Value,
    key: Option<&str>,
) -> Response {
    let mut request = server
        .internal(Method::PATCH, "/v1/me/appearance", "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    if let Some(key) = key {
        request = request.header("Idempotency-Key", key);
    }
    request.send().await.unwrap()
}

#[tokio::test]
async fn change_appearance_reads_back_and_leaves_other_account_untouched() {
    let server = two_people().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_B).await;

    let public = server
        .public_from(
            Method::GET,
            "/api/v1/me/appearance",
            IpAddr::from([127, 0, 0, 1]),
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(public.status(), StatusCode::NOT_FOUND);

    let initial = get_appearance(&server, &alice).await;
    assert_eq!(initial.status(), StatusCode::OK);
    assert_eq!(initial.headers()["cache-control"], "private, no-store");
    let initial: Value = initial.json().await.unwrap();
    assert_eq!(
        initial,
        json!({
            "theme": "device",
            "motion": "device",
            "text": "standard",
            "underline_links": false,
            "single_key_shortcuts": true,
            "time_zone_offered": null,
            "revision": 0,
        })
    );

    let changed = patch_appearance(
        &server,
        &alice,
        json!({"theme": "dark", "motion": "less", "text": "larger", "underline_links": true, "single_key_shortcuts": false, "time_zone_offered": "etc/utc"}),
        None,
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(changed.headers()["cache-control"], "private, no-store");
    let changed: Value = changed.json().await.unwrap();
    assert_eq!(changed["outcome"], "done");
    assert_eq!(changed["theme"], "dark");
    assert_eq!(changed["time_zone_offered"], "Etc/UTC");
    assert_eq!(changed["revision"], 1);

    let bob_view: Value = get_appearance(&server, &bob).await.json().await.unwrap();
    assert_eq!(bob_view, initial);
    server.stop().await;
}

#[tokio::test]
async fn change_appearance_raises_revision_once_and_hints_other_stream() {
    let server = Server::start().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let mut stream = events(&server, &alice, "/v1/namespaces/team/changes")
        .await
        .unwrap();

    let first: Value = patch_appearance(&server, &alice, json!({"theme": "dark"}), None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(first["revision"], 1);
    let hint = stream.hint("person", "display").await.unwrap();
    assert_eq!(hint["scope"], "person");
    assert_eq!(hint["kinds"], json!(["display"]));

    let repeated: Value = patch_appearance(&server, &alice, json!({"theme": "dark"}), None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(repeated["outcome"], "done");
    assert_eq!(repeated["revision"], 1);

    let database = server.open_database().await;
    let query = Query::select()
        .expr_as(Expr::col(Alias::new("id")).count(), Alias::new("total"))
        .from(Alias::new("event"))
        .and_where(Expr::col(Alias::new("operation")).eq("ChangeAppearance"))
        .to_owned();
    let row = database.query_one(&query).await.unwrap().unwrap();
    assert_eq!(row.try_get::<i64>("", "total").unwrap(), 0);
    server.stop().await;
}

#[tokio::test]
async fn change_appearance_refuses_revision_and_changes_nothing() {
    let server = Server::start().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;

    for (body, field) in [
        (json!({"revision": 2}), "revision"),
        (json!({"language": "en"}), "language"),
        (
            json!({"time_zone_offered": "Not/A_Zone"}),
            "time_zone_offered",
        ),
    ] {
        let problem = assert_problem(
            patch_appearance(&server, &alice, body, None).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
        assert!(problem.get("exit_code").is_none());
    }
    let after: Value = get_appearance(&server, &alice).await.json().await.unwrap();
    assert_eq!(after["revision"], 0);
    server.stop().await;
}

#[tokio::test]
async fn change_appearance_refuses_cli_caller() {
    let server = Server::start().await;
    let cli = server.tokens().await;
    let problem = assert_problem(
        patch_appearance(&server, &cli, json!({"theme": "dark"}), None).await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
    assert!(problem.get("exit_code").is_none());
    server.stop().await;
}

#[tokio::test]
async fn get_appearance_omits_members_when_appearance_is_off() {
    let server = Server::configured(|config| {
        config["release"]["appearance"] = json!(false);
    })
    .await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let body: Value = get_appearance(&server, &alice).await.json().await.unwrap();
    assert_eq!(
        body,
        json!({
            "single_key_shortcuts": true,
            "time_zone_offered": null,
            "revision": 0,
        })
    );
    server.stop().await;
}

#[tokio::test]
async fn change_appearance_refuses_unreleased_member_and_changes_nothing() {
    let server = Server::configured(|config| {
        config["release"]["appearance"] = json!(false);
    })
    .await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let problem = assert_problem(
        patch_appearance(&server, &alice, json!({"theme": "dark"}), None).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    assert!(problem["detail"].as_str().unwrap().contains("appearance"));
    assert!(problem.get("exit_code").is_none());
    let after: Value = get_appearance(&server, &alice).await.json().await.unwrap();
    assert_eq!(after["revision"], 0);
    server.stop().await;
}

#[tokio::test]
async fn appearance_refuses_bad_credential_before_unsupported_when_surfaces_are_off() {
    let server = Server::configured(|config| {
        config["release"]["appearance"] = json!(false);
        config["release"]["single_key_shortcuts"] = json!(false);
        config["release"]["profile"] = json!(false);
    })
    .await;
    let denied = server
        .internal(Method::GET, "/v1/me/appearance", "127.0.0.1")
        .bearer_auth("bad")
        .send()
        .await
        .unwrap();
    let problem = assert_problem(denied, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
    assert!(problem.get("exit_code").is_none());

    let unsupported = server
        .internal(Method::DELETE, "/v1/me/appearance", "127.0.0.1")
        .send()
        .await
        .unwrap();
    assert_eq!(unsupported.headers()["cache-control"], "private, no-store");
    let problem = assert_problem(
        unsupported,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    assert!(problem.get("exit_code").is_none());
    server.stop().await;
}

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_ok, create_space, list_page,
    namespace_path, request,
};

#[tokio::test]
async fn activity_release_opens_space_feed_and_keeps_namespace_feed_closed() {
    let server = Server::configured(|settings| settings["release"]["activity"] = json!(true)).await;
    let owner = server.tokens().await;
    let space = create_space(&server, &owner, "Field research").await;
    let path = namespace_path("/feed");
    assert_eq!(space["held"], false);
    assert_problem(
        request(&server, &owner, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let activity = list_page(&server, &owner, &path, &[("space", "field-research")]).await;
    assert_eq!(
        activity["space"],
        json!({"id":space["id"], "slug":"field-research", "name":"Field research"})
    );
    assert_eq!(activity["total"], 0);
    assert_eq!(activity["items"], json!([]));
    assert!(activity["next_before"].is_null());
    assert_problem(
        request(
            &server,
            &owner,
            Method::GET,
            &format!("{path}?space=field-research&kind=results&kind=unknown"),
            Value::Null,
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let cards = vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"; 101].join(",");
    for (suffix, status, code) in [
        (
            "&limit=abc",
            StatusCode::BAD_REQUEST,
            "validation.malformed",
        ),
        ("", StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    ] {
        assert_problem(
            request(
                &server,
                &owner,
                Method::GET,
                &format!("{path}?space=field-research&cards={cards}{suffix}"),
                Value::Null,
            )
            .await,
            status,
            code,
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn feed_release_opens_both_namespace_and_space_reads() {
    let server = Server::configured(|settings| settings["release"]["feed"] = json!(true)).await;
    let owner = server.tokens().await;
    let space = create_space(&server, &owner, "Field research").await;
    let path = namespace_path("/feed");
    let feed = list_page(&server, &owner, &path, &[]).await;
    assert!(feed["space"].is_null());
    let filtered = list_page(&server, &owner, &path, &[("space", "field-research")]).await;
    assert_eq!(filtered["space"]["id"], space["id"]);
    server.stop().await;
}

#[tokio::test]
async fn seen_state_is_default_off() {
    let server = Server::configured(|_| {}).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let path = "/v1/namespaces/team/since-you-looked?read=changed_spaces";
    let response = internal_seen(&server, &browser, path).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn seen_state_is_internal_and_browser_only() {
    let server =
        Server::configured(|settings| settings["release"]["seen_state"] = json!(true)).await;
    let cli = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let agent = server.authorize_agent("Research agent").await.tokens;
    let public = namespace_path("/since-you-looked?read=changed_spaces");
    let path = concat!(
        "/v1/namespaces/team/since-you-looked?read=changed_spaces",
        "&spaces=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    );
    assert_problem(
        request(&server, &cli, Method::GET, &public, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    for (tokens, query) in [
        (&cli, "/v1/namespaces/team/since-you-looked?read=unknown"),
        (&agent, path),
    ] {
        let reply = assert_problem(
            internal_seen(&server, tokens, query).await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
        assert!(reply.get("exit_code").is_none());
        let base = reqwest::Url::parse(&server.api_base()).unwrap();
        let host = &base[url::Position::BeforeHost..url::Position::AfterPort];
        assert_eq!(
            reply["detail"],
            format!("This runs only in a browser signed in to {host}.")
        );
    }
    let response = internal_seen(&server, &browser, path).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(
        response
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        json!({"items":[], "next_cursor":null})
    );
    assert_seen_validation(&server, &browser).await;
    server.stop().await;
}

async fn assert_seen_validation(server: &Server, browser: &Value) {
    for query in [
        "read=counts&mutes=show",
        "read=unseen_cards&mutes=invalid",
        "read=counts&bars=9",
        "read=changed_spaces&cursor=a&spaces=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "read=counts&read=halos",
        "read=halos&ids=invalid",
    ] {
        let path = format!("/v1/namespaces/team/since-you-looked?{query}");
        assert_problem(
            internal_seen(server, browser, &path).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let repeated = "/v1/namespaces/team/since-you-looked?read=counts&kind=results&kind=knowledge";
    let response = internal_seen(server, browser, repeated).await;
    assert_eq!(
        response
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["total"],
        0
    );
}

async fn internal_seen(server: &Server, tokens: &Value, path: &str) -> reqwest::Response {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

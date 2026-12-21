use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, assert_problem, create_space, list_page, namespace_path, request};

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

use std::fs;
use std::process::Output;

use reqwest::Method;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, Database};
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{Server, WAIT, assert_success, create};

#[tokio::test]
async fn export_saves_ready_export_without_new_one() {
    let server = Server::signed_in_with(
        json!({"identity": {"fresh_sign_in_for": "15m", "device_poll_interval_seconds": 1}}),
    )
    .await;
    let space = create(&server, "Export reports").await;
    let first = timeout(WAIT, export_with_confirmation(&server, &space))
        .await
        .unwrap();
    assert_success(&first);
    let ready = export_by_scope(&server, &space).await;
    assert_eq!(ready["state"], "ready");

    let second = server
        .run(&["export", "--space", &space, "--to", "copy.zip"])
        .await;
    assert_success(&second);
    let saved = fs::read(server.directory.path().join("reports.zip")).unwrap();
    assert!(saved.starts_with(b"PK\x03\x04"));
    assert!(
        saved
            .windows(b"manifest.json".len())
            .any(|bytes| bytes == b"manifest.json")
    );
    assert_eq!(ready["size"], saved.len());
    assert_eq!(
        saved,
        fs::read(server.directory.path().join("copy.zip")).unwrap()
    );
    let first = String::from_utf8(first.stdout).unwrap();
    let second = String::from_utf8(second.stdout).unwrap();
    assert!(first.starts_with("Saved reports.zip · "));
    assert!(first.contains(" · ready until "));
    assert_eq!(second, first.replacen("reports.zip", "copy.zip", 1));
    assert_eq!(export_by_scope(&server, &space).await, ready);
}

#[tokio::test]
async fn export_starts_new_one_when_newest_was_voided() {
    let server = Server::signed_in_with(
        json!({"identity": {"fresh_sign_in_for": "15m", "device_poll_interval_seconds": 1}}),
    )
    .await;
    let space = create(&server, "Export reports").await;
    let first = timeout(WAIT, export_with_confirmation(&server, &space))
        .await
        .unwrap();
    assert_success(&first);
    let voided = export_by_scope(&server, &space).await;
    let file = server.directory.path().join("data/lorebay.sqlite3");
    let database = Database::connect(format!("sqlite:{}", file.display()))
        .await
        .unwrap();
    let revoke = Query::update()
        .table(Alias::new("export"))
        .value(Alias::new("revoked_at"), Expr::current_timestamp())
        .value(Alias::new("revoked_by_tombstone_id"), Uuid::now_v7())
        .to_owned();
    database.execute(&revoke).await.unwrap();
    fs::remove_file(server.directory.path().join("reports.zip")).unwrap();

    let next = timeout(WAIT, export_with_confirmation(&server, &space))
        .await
        .unwrap();
    assert_success(&next);
    assert_ne!(export_by_scope(&server, &space).await["id"], voided["id"]);
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario fails immediately when its export cannot start."
)]
async fn export_with_confirmation(server: &Server, space: &str) -> Output {
    let (opener, _) = server.browser_opener();
    let child = server
        .cli(&["export", "--space", space, "--to", "reports.zip"])
        .env("BROWSER", opener)
        .spawn()
        .unwrap();
    let actions = [
        "starting an export of Export reports",
        "saving the export of Export reports",
    ];
    server.finish_confirming(child, &actions).await
}

async fn export_by_scope(server: &Server, space: &str) -> Value {
    server
        .json(
            Method::GET,
            &format!("/v1/namespaces/team/exports?space={space}"),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await
}

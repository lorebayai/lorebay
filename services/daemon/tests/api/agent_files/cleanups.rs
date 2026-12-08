use std::fs::{self, File, FileTimes};
use std::time::UNIX_EPOCH;

use chrono::DateTime;

use reqwest::StatusCode;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use url::Url;

use crate::helpers::{Server, assert_problem, file_key, upload_ok};

use super::helpers::{complete, prepare, register};

const FILE_COUNT: usize = 101;
const INTERVAL_SECONDS: u64 = 5;

#[tokio::test]
async fn abandoned_cleanup_removes_multiple_batches_without_waiting_another_interval() {
    let mut server = Server::start().await;
    for message in [
        "abandoned file cleanup finished",
        "orphaned file cleanup finished",
        "local file cleanup finished",
    ] {
        server.wait_for_worker_event(message).await;
    }
    let (_, agent, task) = prepare(&server).await;
    let mut locations = Vec::new();
    for _ in 0..FILE_COUNT {
        let registration = register(&server, &agent, &task).await;
        upload_ok(&server, &registration, "Abandoned").await;
        let url = Url::parse(registration["upload_url"].as_str().unwrap()).unwrap();
        locations.push(url.path_segments().unwrap().next_back().unwrap().to_owned());
    }
    let database = server.open_database().await;
    database
        .execute(Query::update().table(Alias::new("space_agent_file")).value(
            Alias::new("created_at"),
            Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
        ))
        .await
        .unwrap();
    database.close().await.unwrap();
    let files = server.directory.path().join("data/agent_files");
    for location in &locations {
        assert!(files.join(location).exists());
    }
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, |config| {
        config["file_cleanup_interval_seconds"] = serde_json::json!(INTERVAL_SECONDS);
        config["telemetry"]["log_filter"] = serde_json::json!("debug".to_owned());
    })
    .await;
    server
        .wait_for_worker_event("abandoned file cleanup started")
        .await;
    let event = server
        .finish_worker_round(
            "abandoned file cleanup started",
            "abandoned file cleanup finished",
        )
        .await;
    assert_eq!(event["removed"], FILE_COUNT.to_string());
    for location in &locations {
        assert!(!files.join(location).exists());
    }
    for key in [file_key(1), file_key(101)] {
        assert_problem(
            complete(&server, &agent, &task, &key).await,
            StatusCode::NOT_FOUND,
            "agent_file.not_found",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn orphan_cleanup_removes_multiple_pages_without_waiting_another_interval() {
    let mut server = Server::start().await;
    for message in [
        "abandoned file cleanup finished",
        "orphaned file cleanup finished",
        "local file cleanup finished",
    ] {
        server.wait_for_worker_event(message).await;
    }
    let files = server.directory.path().join("data/agent_files");
    let old = FileTimes::new().set_modified(UNIX_EPOCH);
    for number in 0..FILE_COUNT {
        let location = format!("41000000-0000-7000-8000-{number:012}");
        File::create(files.join(location))
            .unwrap()
            .set_times(old)
            .unwrap();
    }
    assert_eq!(fs::read_dir(&files).unwrap().count(), FILE_COUNT);
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, |config| {
        config["file_cleanup_interval_seconds"] = serde_json::json!(INTERVAL_SECONDS);
        config["telemetry"]["log_filter"] = serde_json::json!("debug".to_owned());
    })
    .await;
    server
        .wait_for_worker_event("orphaned file cleanup started")
        .await;
    let event = server
        .finish_worker_round(
            "orphaned file cleanup started",
            "orphaned file cleanup finished",
        )
        .await;
    assert_eq!(event["removed"], FILE_COUNT.to_string());
    assert_eq!(fs::read_dir(&files).unwrap().count(), 0);
    server.stop().await;
}

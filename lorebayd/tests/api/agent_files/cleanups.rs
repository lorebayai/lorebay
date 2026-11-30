use std::fs::{self, File, FileTimes};
use std::time::UNIX_EPOCH;

use reqwest::StatusCode;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, Database};
use url::Url;

use crate::helpers::{Server, TraceMode, assert_problem};

use super::helpers::{complete, prepare, register, upload_ok};

const FILE_COUNT: usize = 101;
const INTERVAL_SECONDS: u64 = 5;

#[tokio::test]
async fn abandoned_cleanup_removes_multiple_batches_without_waiting_another_interval() {
    let server = Server::start().await;
    let (_, agent, task) = prepare(&server).await;
    let mut locations = Vec::new();
    for _ in 0..FILE_COUNT {
        let registration = register(&server, &agent, &task).await;
        upload_ok(&server, &registration, "Abandoned").await;
        let url = Url::parse(registration["upload_url"].as_str().unwrap()).unwrap();
        locations.push(url.path_segments().unwrap().next_back().unwrap().to_owned());
    }
    let database = Database::connect(format!(
        "sqlite://{}",
        server
            .directory
            .path()
            .join("data/lorebay.sqlite3")
            .display()
    ))
    .await
    .unwrap();
    database
        .execute(
            Query::update()
                .table(Alias::new("space_agent_file"))
                .value(Alias::new("created_at"), Expr::value(0_i64)),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, |config| {
        config.file_cleanup_interval_seconds = INTERVAL_SECONDS;
    })
    .await;
    let files = server.directory.path().join("data/agent_files");
    for location in &locations {
        assert!(files.join(location).exists());
    }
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
    for key in ["FL-1", "FL-101"] {
        assert_problem(
            complete(&server, &agent, &task, key).await,
            StatusCode::NOT_FOUND,
            "agent_file.not_found",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn orphan_cleanup_removes_multiple_pages_without_waiting_another_interval() {
    let server = Server::start().await;
    let files = server.directory.path().join("data/agent_files");
    let old = FileTimes::new().set_modified(UNIX_EPOCH);
    for number in 0..FILE_COUNT {
        let location = format!("41000000-0000-7000-8000-{number:012}");
        File::create(files.join(location))
            .unwrap()
            .set_times(old)
            .unwrap();
    }
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, |config| {
        config.file_cleanup_interval_seconds = INTERVAL_SECONDS;
    })
    .await;
    assert_eq!(fs::read_dir(&files).unwrap().count(), FILE_COUNT);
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

#[tokio::test]
async fn orphan_cleanup_lists_retained_directory_with_linear_metadata_work() {
    let server = Server::start().await;
    let files = server.directory.path().join("data/agent_files");
    const COUNT: usize = 201;
    for number in 0..COUNT {
        File::create(files.join(format!("41000000-0000-7000-8000-{number:012}"))).unwrap();
    }
    let directory = server.stop().await;
    let mut server = Server::traced_restart(directory, TraceMode::Count).await;
    server
        .wait_for_worker_event("orphaned file cleanup started")
        .await;
    let event = server
        .finish_worker_round(
            "orphaned file cleanup started",
            "orphaned file cleanup finished",
        )
        .await;
    assert_eq!(event["removed"], "0");
    server
        .wait_for_worker_event("local file cleanup finished")
        .await;
    let directory = server.stop().await;
    let trace = fs::read_to_string(directory.path().join("syscalls.log")).unwrap();
    let stats = trace
        .lines()
        .filter(|line| {
            line.contains("/agent_files/")
                && (line.contains("statx(") || line.contains("newfstatat("))
        })
        .count();
    assert!(
        stats <= 2 * COUNT,
        "one orphan walk plus one local-leftover walk must stat each file at most once: {stats} calls for {COUNT} files"
    );
    assert_eq!(fs::read_dir(files).unwrap().count(), COUNT);
    println!("metadata calls={stats}, retained files={COUNT}");
}

#[tokio::test]
async fn orphan_cleanup_finishes_with_slow_metadata_reads() {
    let server = Server::start().await;
    let files = server.directory.path().join("data/agent_files");
    for number in 0..FILE_COUNT {
        File::create(files.join(format!("41000000-0000-7000-8000-{number:012}"))).unwrap();
    }
    let directory = server.stop().await;
    let mut server = Server::traced_restart(directory, TraceMode::SlowMetadata).await;
    server
        .wait_for_worker_event("orphaned file cleanup started")
        .await;
    let event = server
        .finish_worker_round(
            "orphaned file cleanup started",
            "orphaned file cleanup finished",
        )
        .await;
    assert_eq!(event["removed"], "0");
    server
        .wait_for_worker_event("local file cleanup finished")
        .await;
    let directory = server.stop().await;
    assert_eq!(
        fs::read_dir(directory.path().join("data/agent_files"))
            .unwrap()
            .count(),
        FILE_COUNT
    );
}

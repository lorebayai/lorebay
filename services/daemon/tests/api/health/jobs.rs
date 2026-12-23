use std::time::Duration;

use chrono::DateTime;
use reqwest::Method;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{Directory, Server, namespace_path};

const MESSAGES: [&str; 1] = ["retention sweep finished"];

#[tokio::test]
async fn two_daemons_run_each_cleanup_once() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let Some(url) = directory.database_url() else {
        return;
    };
    let mut first = Server::restart_configured(directory, |config| {
        configure(config);
        config["roles"] = json!(["serve"]);
    })
    .await;
    split_roles_cleanup(&mut first, &url).await;
    let mut first = Server::restart_configured(first.stop_gracefully().await, configure).await;
    for message in MESSAGES {
        first.wait_for_worker_event(message).await;
    }
    assert_leases_held(&first).await;
    let mut second = start_peer(&first, &url, None).await;
    // Supervisor emits no log on empty poll rounds, so hold both past one 5s ROUND_INTERVAL.
    sleep(Duration::from_secs(6)).await;
    assert_leases_held(&first).await;
    assert!(second.worker_events_so_far().iter().all(|event| {
        !event
            .get("message")
            .is_some_and(|message| MESSAGES.contains(&message.as_str()))
    }));
    let directory = first.stop_gracefully().await;
    timeout(Duration::from_secs(15), async {
        for message in MESSAGES {
            second.wait_for_worker_event(message).await;
        }
    })
    .await
    .unwrap();
    second.stop_gracefully().await;
    drop(directory);
}

async fn assert_leases_held(server: &Server) {
    let database = server.open_database().await;
    for (class, key) in [(0x6a6f_6273, 1), (0x6a6f_6273, 11)] {
        let row = database
            .query_one(
                Query::select().expr(
                    Func::cust(Alias::new("pg_try_advisory_lock"))
                        .args([Expr::value(class), Expr::value(key)]),
                ),
            )
            .await
            .unwrap()
            .unwrap();
        assert!(
            !row.try_get_by_index::<bool>(0).unwrap(),
            "lease {class}:{key} must be held before ready"
        );
    }
    database.close().await.unwrap();
}

fn configure(config: &mut Value) {
    config["jobs"]["leases"] = json!("postgres");
    config["live"]["bus"] = json!("postgres");
    config["telemetry"]["log_filter"] = json!("debug");
}

async fn start_peer(first: &Server, url: &str, role: Option<&str>) -> Server {
    let key_file = first.directory.path().join("data/keys");
    Server::configured(|config| {
        configure(config);
        if let Some(role) = role {
            config["roles"] = json!([role]);
        }
        config["database_url"] = json!(url);
        config["storage"]["key_file"] = json!(key_file);
    })
    .await
}

async fn split_roles_cleanup(serve: &mut Server, url: &str) {
    let person = serve.tokens().await;
    let key = Uuid::now_v7().to_string();
    let spaces_url = format!("{}{}", serve.api_base(), namespace_path("/spaces"));
    let client = serve.client.clone();
    let create_space = |name: &str| {
        client
            .request(Method::POST, &spaces_url)
            .bearer_auth(person["access_token"].as_str().unwrap())
            .header("Idempotency-Key", &key)
            .json(&json!({"name": name}))
            .send()
    };
    assert_eq!(
        create_space("Split roles").await.unwrap().status(),
        reqwest::StatusCode::CREATED
    );
    let database = serve.open_database().await;
    database
        .execute(Query::update().table(Alias::new("idempotency_run")).value(
            Alias::new("expires_at"),
            DateTime::from_timestamp(0, 0).unwrap().fixed_offset(),
        ))
        .await
        .unwrap();
    database.close().await.unwrap();
    let mut work = start_peer(serve, url, Some("work")).await;
    work.wait_for_worker_event("retention sweep finished").await;
    assert!(
        serve.worker_events_so_far().iter().all(|event| {
            !event.get("message").is_some_and(|message| {
                MESSAGES.contains(&message.as_str()) || message.contains("cleanup")
            })
        }),
        "Serve must run no retention or cleanup while Work performs its rounds"
    );
    assert_eq!(
        create_space("After retention").await.unwrap().status(),
        reqwest::StatusCode::CREATED
    );
    work.stop_gracefully().await;
}

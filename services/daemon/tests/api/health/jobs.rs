use std::time::Duration;

use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::helpers::{REDIRECT_URI, Server, api, assert_problem, request};

const MESSAGES: [&str; 4] = [
    "expired credential cleanup finished",
    "abandoned file cleanup finished",
    "orphaned file cleanup finished",
    "local file cleanup finished",
];

#[tokio::test]
async fn two_daemons_run_each_cleanup_once() {
    let mut first = Server::configured(|config| {
        configure(config);
        config["roles"] = json!(["serve"]);
    })
    .await;
    let Some(url) = first.directory.database_url() else {
        first.stop().await;
        return;
    };
    split_roles_cleanup(&mut first, &url).await;
    let mut first = Server::restart_configured(first.stop().await, configure).await;
    let database = first.open_database().await;
    for (class, key) in [
        (0x6a6f_6273, 11),
        (0x6c62_7964, 1),
        (0x6c62_7964, 2),
        (0x6c62_7964, 3),
    ] {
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
    let mut second = start_peer(&first, &url, None).await;
    first.worker_events_so_far();
    for _ in 0..3 {
        for message in MESSAGES {
            first.wait_for_worker_event(message).await;
        }
    }
    assert!(second.worker_events_so_far().iter().all(|event| {
        !event
            .get("message")
            .is_some_and(|message| MESSAGES.contains(&message.as_str()))
    }));
    let directory = first.stop().await;
    timeout(Duration::from_secs(15), async {
        for message in MESSAGES {
            second.wait_for_worker_event(message).await;
        }
    })
    .await
    .unwrap();
    second.stop().await;
    drop(directory);
}

fn configure(config: &mut Value) {
    config["jobs"]["leases"] = json!("postgres");
    config["file_cleanup_interval_seconds"] = json!(1);
    config["credential_cleanup_interval_seconds"] = json!(1);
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
    let (person, input) = unused_client_request(serve).await;
    serve
        .expire_oauth_credential("oauth_client", "created_at")
        .await;
    let mut work = start_peer(serve, url, Some("work")).await;
    let event = work
        .wait_for_worker_event("expired credential cleanup finished")
        .await;
    assert_eq!(
        event["unused_clients"], "1",
        "Work must remove the unused client registered through Serve"
    );
    for _ in 0..2 {
        work.wait_for_worker_event("expired credential cleanup finished")
            .await;
    }
    assert!(
        serve.worker_events_so_far().iter().all(|event| {
            !event
                .get("message")
                .is_some_and(|message| message.contains("cleanup"))
        }),
        "Serve must run no cleanup while Work performs its rounds"
    );
    let response = request(
        serve,
        &person,
        Method::POST,
        &api("/authorization-request"),
        input,
    )
    .await;
    assert!(!response.headers().contains_key("location"));
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "client_id");
    assert!(problem.get("redirect_url").is_none());
    work.stop().await;
}

async fn unused_client_request(serve: &Server) -> (Value, Value) {
    let person = serve.tokens().await;
    let client = serve.register_client("Split roles").await;
    let input = json!({
        "client_id":client, "redirect_uri":REDIRECT_URI, "response_type":"code",
        "code_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        "code_challenge_method":"S256", "resource":serve.mcp_resource,
    });
    let response = request(
        serve,
        &person,
        Method::POST,
        &api("/authorization-request"),
        input.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "client_name": "Split roles",
            "redirect_host": "127.0.0.1",
            "default_agent_name": "Split roles"
        })
    );
    (person, input)
}

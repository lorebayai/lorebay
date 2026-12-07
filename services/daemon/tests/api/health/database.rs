use std::fs;
use std::net::TcpListener;

use lorebay_database::MIGRATION_LOCK;

use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Child;
use tokio::process::Command;
use tokio::task::{JoinHandle, yield_now};
use tokio::time::timeout;

use crate::helpers::{Directory, TEST_TIMEOUT};

use super::{executable_config, start_executable, stop_executable, table_names};

#[tokio::test]
async fn startup_refuses_unreachable_postgres_and_names_setting() {
    let directory = TempDir::new().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "postgres://operator:private-password@{}/unreachable",
        listener.local_addr().unwrap()
    );
    let config = executable_config(directory.path(), &directory.path().join("data"), None).await;
    let dotenv = directory.path().join("server.env");
    fs::write(&dotenv, format!("LOREBAY__DATABASE_URL={url}\n")).unwrap();
    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(config)
            .arg("--dotenv")
            .arg(dotenv)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("database_url"), "{error}");
    assert!(!error.contains(&url), "connection URL leaked");
    assert!(
        !error.contains("private-password"),
        "database password leaked"
    );
}

#[tokio::test]
async fn startup_refuses_invalid_database_setting_without_disclosing_value() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    for url in [
        "mysql://private-password",
        "postgres://",
        "invalid-private-password",
    ] {
        let mut value =
            serde_json::from_slice::<serde_json::Value>(&fs::read(&config).unwrap()).unwrap();
        value["database_url"] = json!(url);
        fs::write(&config, value.to_string()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(&config)
            .env_clear()
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("database_url"), "{error}");
        assert!(!error.contains("private-password"));
        assert!(!data.exists());
    }
}

#[tokio::test]
async fn startup_waits_for_postgres_transaction_lock_before_migrations() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    if directory.database_url().is_none() {
        return;
    }
    let database = directory.open_database().await;
    let transaction = database.begin().await.unwrap();
    transaction
        .query_one(
            Query::select()
                .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
        )
        .await
        .unwrap();
    let observer = directory.open_database().await;
    let config = executable_config(
        directory.path(),
        &directory.path().join("data"),
        directory.database_url(),
    )
    .await;
    let startup = tokio::spawn(async move { start_executable(&config).await });
    wait_for_startup_lock(&observer, &startup).await;
    assert!(table_names(&observer).await.is_empty());
    transaction.commit().await.unwrap();
    let (mut child, _) = startup.await.unwrap();
    assert!(
        table_names(&observer)
            .await
            .iter()
            .any(|table| table == "space_person")
    );
    stop_executable(&mut child).await;
    observer.close().await.unwrap();
    database.close().await.unwrap();
    assert!(!directory.path().join("data/lorebay.sqlite3").exists());
}

async fn wait_for_startup_lock(
    database: &DatabaseConnection,
    startup: &JoinHandle<(Child, Vec<Value>)>,
) {
    timeout(TEST_TIMEOUT, async {
        loop {
            let waiting = database
                .query_one(
                    Query::select()
                        .expr(Expr::value(1))
                        .from(Alias::new("pg_locks"))
                        .and_where(Expr::col(Alias::new("locktype")).eq("advisory"))
                        .and_where(Expr::col(Alias::new("granted")).eq(false))
                        .and_where(
                            Expr::col(Alias::new("database")).in_subquery(
                                Query::select()
                                    .column(Alias::new("oid"))
                                    .from(Alias::new("pg_database"))
                                    .and_where(
                                        Expr::col(Alias::new("datname"))
                                            .eq(Func::cust(Alias::new("current_database"))),
                                    )
                                    .to_owned(),
                            ),
                        ),
                )
                .await
                .unwrap();
            if waiting.is_some() {
                break;
            }
            assert!(!startup.is_finished(), "startup did not wait for the lock");
            yield_now().await;
        }
    })
    .await
    .unwrap();
}

use std::fs;

use sea_orm::sea_query::{Alias, ColumnDef, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::timeout;
use url::Url;

use crate::helpers::{Directory, TEST_TIMEOUT};

use super::{
    assert_refused_directory_unchanged, directory_contents, executable_config, table_names,
};

#[tokio::test]
async fn startup_refuses_unknown_migration_without_changing_database() {
    for tenant in [false, true] {
        let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
        let data = directory.path().join("data");
        fs::create_dir(&data).unwrap();
        let database = directory.open_database().await;
        write_history(&database, "lorebay_migration", Some("m20990101_99_unknown")).await;
        if tenant {
            database
                .execute(
                    Table::create()
                        .table(Alias::new("space_tenant"))
                        .col(ColumnDef::new(Alias::new("marker")).text()),
                )
                .await
                .unwrap();
        }
        let before_tables = table_names(&database).await;
        database.close().await.unwrap();
        let before = directory_contents(&data);
        let config = executable_config(directory.path(), &data, directory.database_url()).await;
        let output = timeout(
            TEST_TIMEOUT,
            Command::new(env!("CARGO_BIN_EXE_lorebayd"))
                .arg("--config")
                .arg(config)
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
        assert_eq!(
            error,
            "Error: Database holds migration m20990101_99_unknown, which this build doesn't have; it was written by a newer build.\n"
        );
        assert!(!error.contains("lorebayd ready"), "{error}");
        assert_eq!(directory_contents(&data), before);
        let database = directory.open_database().await;
        assert_eq!(table_names(&database).await, before_tables);
        let rows = database
            .query_all(
                Query::select()
                    .column(Alias::new("version"))
                    .from(Alias::new("lorebay_migration")),
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].try_get::<String>("", "version").unwrap(),
            "m20990101_99_unknown"
        );
        database.close().await.unwrap();
    }
}

#[tokio::test]
async fn startup_refuses_old_history_tables_regardless_of_version() {
    for (history, version) in [
        ("space_migration", None),
        ("seaql_migrations", None),
        (
            "space_migration",
            Some("m20261125_000001_create_space_tables"),
        ),
        (
            "seaql_migrations",
            Some("m20261125_000001_create_product_tables"),
        ),
    ] {
        let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
        let data = directory.path().join("data");
        fs::create_dir(&data).unwrap();
        let database = directory.open_database().await;
        write_history(&database, history, version).await;
        database.close().await.unwrap();
        if history == "space_migration" && version.is_none() {
            assert_exact_earlier_release_refusal(&directory).await;
        }
        assert_refused_directory_unchanged(directory.path(), directory.database_url()).await;
        let database = directory.open_database().await;
        assert_eq!(table_names(&database).await, [history]);
        database.close().await.unwrap();
    }
}

async fn assert_exact_earlier_release_refusal(directory: &Directory) {
    let data = directory.path().join("data");
    let database_url = directory.database_url();
    let config = executable_config(directory.path(), &data, database_url.clone()).await;
    let before = directory_contents(&data);
    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(config)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let expected = if let Some(database_url) = database_url {
        let url = Url::parse(&database_url).unwrap();
        format!(
            "Postgres database {} was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts.",
            url.path().trim_start_matches('/')
        )
    } else {
        format!(
            "Data directory {} was written by an earlier release. Delete it and restart with an empty data directory; the users file recreates the accounts.",
            data.display()
        )
    };
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(error, format!("Error: {expected}\n"));
    assert_eq!(directory_contents(&data), before);
}

async fn write_history(database: &DatabaseConnection, history: &str, version: Option<&str>) {
    database
        .execute(
            Table::create()
                .table(Alias::new(history))
                .col(
                    ColumnDef::new(Alias::new("version"))
                        .text()
                        .not_null()
                        .primary_key(),
                )
                .col(
                    ColumnDef::new(Alias::new("applied_at"))
                        .big_integer()
                        .not_null(),
                ),
        )
        .await
        .unwrap();
    if let Some(version) = version {
        database
            .execute(
                Query::insert()
                    .into_table(Alias::new(history))
                    .columns([Alias::new("version"), Alias::new("applied_at")])
                    .values_panic([version.into(), 0_i64.into()]),
            )
            .await
            .unwrap();
    }
}

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use reqwest::{Client, StatusCode};
use sea_orm::sea_query::{Alias, ColumnDef, Expr, ExprTrait, IntoTableRef, Order, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::timeout;
use url::Url;

use crate::helpers::{
    Directory, STARTUP_TIMEOUT, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, create_space,
    list, namespace_path, sqlite_database, write_users,
};

#[tokio::test]
async fn readiness_command_reports_ready_and_unreachable_servers() {
    let server = Server::start().await;
    let config = server.directory.path().join("probe.json");
    let dotenv = server.directory.path().join("probe.env");
    fs::write(
        &config,
        json!({"database_url":format!("sqlite:{}", server.directory.path().join("probe.sqlite3").display()), "org":{"name":"Team", "slug":"team"}, "listen_address": "127.0.0.1:0",
            "bases":{"web":"https://lorebay.test","api":"https://api.lorebay.test/v2"},
            "identity": {"hash_key": Server::TEST_HASH_KEY},
            "telemetry":{"otlp_endpoint":"file:///tmp/lorebay-collector"}}).to_string(),
    )
    .unwrap();
    fs::write(
        &dotenv,
        format!(
            "LOREBAY__INTERNAL_LISTEN_ADDRESS=0.0.0.0:{}\n",
            server.internal_listen_address.port()
        ),
    )
    .unwrap();
    let probe = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
        command
            .args(["readiness", "--config"])
            .arg(&config)
            .arg("--dotenv")
            .arg(&dotenv)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2");
        command
    };
    let ready = timeout(TEST_TIMEOUT, probe().output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        ready.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ready.stderr)
    );
    let _directory = server.stop().await;
    let unreachable = timeout(TEST_TIMEOUT, probe().output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unreachable.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unreachable.stderr).contains("could not request /readyz"));
    fs::write(&dotenv, "").unwrap();
    let missing = timeout(TEST_TIMEOUT, probe().output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing internal_listen_address"));
}

#[tokio::test]
async fn restart_preserves_spaces_and_sign_ins() {
    let server = Server::start().await;
    for path in ["/healthz", "/readyz"] {
        let response = server.get(path).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"status": "ok"})
        );
    }
    let person = server.tokens().await;
    let space = create_space(&server, &person, "Persistent space").await;
    let directory = server.stop().await;
    let restarted = Server::restart_serving(directory).await;
    assert_eq!(
        list(&restarted, &person, &namespace_path("/spaces")).await,
        json!([space])
    );
    assert_eq!(
        restarted
            .refresh_oauth("lorebay-cli", person["refresh_token"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(restarted.get("/readyz").await.status(), StatusCode::OK);
    restarted.stop().await;
}

#[tokio::test]
async fn check_readiness_fails_when_shutdown_has_begun() {
    let mut server = Server::start().await;
    server.begin_shutdown();
    server
        .wait_for_status("/readyz", StatusCode::SERVICE_UNAVAILABLE)
        .await;
    let client = Client::builder()
        .pool_max_idle_per_host(0)
        .timeout(TEST_TIMEOUT)
        .no_proxy()
        .build()
        .unwrap();
    let response = client
        .get(format!("http://{}/readyz", server.address))
        .send()
        .await
        .expect("new connection after shutdown receives readiness response");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(response.headers()["retry-after"], "1");
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["type"], "about:blank");
    assert_eq!(body["title"], "Service Unavailable");
    assert_eq!(body["status"], 503);
    assert_eq!(body["code"], "server.not_ready");
    assert_eq!(body["exit_code"], 8);
    assert_eq!(
        body["detail"],
        "This Lorebay server isn't ready. Try again in a moment."
    );
    let response = client
        .get(format!("http://{}/healthz", server.address))
        .send()
        .await
        .expect("new connection after shutdown receives liveness response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"status": "ok"})
    );
    server.finish_shutdown().await;
}

#[tokio::test]
async fn shut_down_completes_in_flight_request() {
    let mut server = Server::start().await;
    let [public, internal, render] = server.listener_addresses;
    assert_eq!(BTreeSet::from(server.listener_addresses).len(), 3);
    let response = server
        .client
        .get(format!("http://{render}/readyz"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let uploads = [
        server.begin_upload(public).await,
        server.begin_upload(internal).await,
    ];
    server.begin_shutdown();
    server
        .wait_for_status("/readyz", StatusCode::SERVICE_UNAVAILABLE)
        .await;
    for address in [public, internal] {
        let response = server
            .client
            .get(format!("http://{address}/readyz"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "server.not_ready"
        );
    }
    server.wait_for_listener_to_close().await;
    for mut upload in uploads {
        let completion = async {
            let mut response = String::new();
            upload.write_all(b"{}").await.unwrap();
            upload.read_to_string(&mut response).await.unwrap();
            assert!(
                response.starts_with("HTTP/1.1 404 Not Found\r\n"),
                "{response}"
            );
            let body = response.split_once("\r\n\r\n").unwrap().1;
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap(),
                json!({
                    "type": "about:blank", "title": "Not found", "status": 404,
                    "code": "not_found.generic",
                    "detail": "The path doesn't exist or you don't have access.", "exit_code": 4
                })
            );
        };
        timeout(TEST_TIMEOUT, completion).await.unwrap();
    }
    server.finish_shutdown().await;
}

#[tokio::test]
async fn shut_down_finishes_when_client_stalls() {
    let mut server = Server::start().await;
    let mut upload = server.begin_upload(server.address).await;
    let started = Instant::now();
    server.begin_shutdown();
    server
        .wait_for_status("/readyz", StatusCode::SERVICE_UNAVAILABLE)
        .await;
    server.finish_shutdown().await;
    assert!(started.elapsed() >= Duration::from_secs(10));
    let mut byte = [0];
    let read = timeout(TEST_TIMEOUT, upload.read(&mut byte)).await.unwrap();
    assert!(
        matches!(read, Ok(0) | Err(_)),
        "stalled connection remains open"
    );
}

#[tokio::test]
async fn startup_creates_data_directory_private_to_its_user() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("notice-data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    for (bases, count) in [(json!({}), 1), (json!({"web":"http://127.0.0.1:8080"}), 0)] {
        settings["bases"] = bases;
        fs::write(&config, settings.to_string()).unwrap();
        let (mut child, logs) = start_executable(&config).await;
        let notices: Vec<_> = logs
            .iter()
            .filter(|entry| {
                entry["fields"]["message"]
                    .as_str()
                    .is_some_and(|message| message.starts_with("bases.web is not set;"))
            })
            .collect();
        assert_eq!(notices.len(), count, "{logs:?}");
        if count == 1 {
            assert!(
                notices[0]["fields"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("http://127.0.0.1:8080")
            );
        }
        stop_executable(&mut child).await;
    }
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("missing-parent/data");
    let database = data.join("lorebay.sqlite3");
    let config = executable_config(directory.path(), &data, None).await;
    let mut keys = None;
    assert!(!data.exists());
    for (directory_mode, database_mode) in [(0o700, 0o600), (0o755, 0o644)] {
        if data.exists() {
            fs::set_permissions(&data, Permissions::from_mode(directory_mode)).unwrap();
            fs::set_permissions(&database, Permissions::from_mode(database_mode)).unwrap();
        }
        let (mut child, _) = start_executable(&config).await;
        for (path, expected) in [
            (data.clone(), directory_mode),
            (database.clone(), database_mode),
            (data.join("keys"), 0o600),
        ] {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, expected, "{}", path.display());
        }
        stop_executable(&mut child).await;
        assert_migration_histories(&database).await;
        let written = ["keys"].map(|name| fs::read(data.join(name)).unwrap());
        if let Some(previous) = &keys {
            assert_eq!(&written, previous);
        }
        keys = Some(written);
    }
}

#[tokio::test]
async fn startup_refuses_library_table_conflict_without_changing_database() {
    assert_migration_conflict_unchanged("space_task").await;
}

#[tokio::test]
async fn startup_refuses_product_table_conflict_without_changing_database() {
    assert_migration_conflict_unchanged("oauth_client").await;
}

#[tokio::test]
async fn startup_refuses_earlier_data_directory_without_changing_database() {
    let directory = TempDir::new().unwrap();
    write_migration_histories(
        directory.path(),
        &[("seaql_migrations", "m20261116_000001_create_tables")],
    )
    .await;
    assert_refused_directory_unchanged(directory.path(), None).await;
}

#[tokio::test]
async fn startup_refuses_v01_data_directory_without_changing_database() {
    let histories = [
        ("space_migration", "m20261118_000001_create_space_tables"),
        ("seaql_migrations", "m20261118_000001_create_product_tables"),
    ];
    for recorded in [&histories[..], &histories[..1], &histories[1..]] {
        let directory = TempDir::new().unwrap();
        write_migration_histories(directory.path(), recorded).await;
        assert_refused_directory_unchanged(directory.path(), None).await;
    }
}

#[tokio::test]
async fn startup_refuses_data_directory_from_earlier_release() {
    for (table, earlier) in [
        ("space_tenant", "earlier_space_tenant"),
        ("space_agent_file", "space_artifact"),
    ] {
        let directory = Server::start().await.stop().await;
        let database = directory.open_database().await;
        database
            .execute(
                &Table::rename()
                    .table(Alias::new(table), Alias::new(earlier))
                    .to_owned(),
            )
            .await
            .unwrap();
        let tables = table_names(&database).await;
        database.close().await.unwrap();
        assert_refused_directory_unchanged(directory.path(), directory.database_url()).await;
        let database = directory.open_database().await;
        assert_eq!(table_names(&database).await, tables);
        database.close().await.unwrap();
    }
}

async fn assert_migration_conflict_unchanged(table: &str) {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    fs::create_dir(&data).unwrap();
    let database = directory.open_database().await;
    write_conflicting_table(&database, table).await;
    database.close().await.unwrap();
    let before = directory_contents(&data);
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(&config)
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
    assert!(error.contains(table), "{error}");
    assert!(error.contains("already exists"), "{error}");
    assert!(error.contains("database_url"), "{error}");
    if directory.database_url().is_none() {
        assert!(
            !error.contains(&data.join("lorebay.sqlite3").display().to_string()),
            "SQLite URL path leaked"
        );
    }
    assert_eq!(directory_contents(&data), before);
    let database = directory.open_database().await;
    let tables = table_names(&database).await;
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0], table);
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("marker"))
                .from(Alias::new(table)),
        )
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].try_get::<String>("", "marker").unwrap(),
        "preserved"
    );
    database.close().await.unwrap();
}

async fn table_names(database: &DatabaseConnection) -> Vec<String> {
    let (table, column, filter, value) = if database.get_database_backend() == DbBackend::Postgres {
        (
            "information_schema.tables",
            "table_name",
            "table_schema",
            "public",
        )
    } else {
        ("sqlite_master", "name", "type", "table")
    };
    let source = if database.get_database_backend() == DbBackend::Postgres {
        (Alias::new("information_schema"), Alias::new("tables")).into_table_ref()
    } else {
        Alias::new(table).into_table_ref()
    };
    database
        .query_all(
            Query::select()
                .column(Alias::new(column))
                .from(source)
                .and_where(Expr::col(Alias::new(filter)).eq(value))
                .order_by(Alias::new(column), Order::Asc),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.try_get("", column).unwrap())
        .collect()
}

async fn write_conflicting_table(database: &DatabaseConnection, table: &str) {
    database
        .execute(
            Table::create()
                .table(Alias::new(table))
                .col(ColumnDef::new(Alias::new("marker")).text()),
        )
        .await
        .unwrap();
    database
        .execute(
            Query::insert()
                .into_table(Alias::new(table))
                .columns([Alias::new("marker")])
                .values_panic(["preserved".into()]),
        )
        .await
        .unwrap();
}

async fn assert_migration_histories(path: &Path) {
    let database = connect_without_foreign_keys(path).await;
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("version"))
                .from(Alias::new("lorebay_migration"))
                .order_by(Alias::new("version"), Order::Asc),
        )
        .await
        .unwrap();
    let actual: Vec<String> = rows
        .into_iter()
        .map(|row| row.try_get("", "version").unwrap())
        .collect();
    assert_eq!(actual, expected_migrations());
    let tables = table_names(&database).await;
    assert!(
        !tables
            .iter()
            .any(|name| name == "space_migration" || name == "seaql_migrations")
    );
    for table in ["space", "space_person"] {
        let rows = database
            .query_all(
                Query::select()
                    .column(Alias::new("name"))
                    .from(Alias::new("sqlite_master"))
                    .and_where(Expr::col(Alias::new("type")).eq("table"))
                    .and_where(Expr::col(Alias::new("name")).eq(table)),
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
    }
    database.close().await.unwrap();
}

fn expected_migrations() -> Vec<String> {
    [
        "01_create_tenancy",
        "02_create_accounts",
        "03_create_spaces",
        "04_create_agents",
        "05_create_tasks",
        "06_create_knowledge",
        "07_create_requests",
        "08_create_files",
        "09_create_events",
        "10_create_storage",
        "11_create_http",
        "12_create_jobs",
        "13_create_live",
        "14_create_notifications",
        "15_create_audit",
        "16_create_sign_up",
        "18_create_server",
    ]
    .map(|suffix| format!("m20261201_{suffix}"))
    .to_vec()
}

async fn write_migration_histories(directory: &Path, histories: &[(&str, &str)]) {
    let data = directory.join("data");
    fs::create_dir(&data).unwrap();
    let filename = data.join("lorebay.sqlite3");
    let database = sqlite_database(&filename).await;
    for (history, migration) in histories {
        let history = Alias::new(*history);
        let version = Alias::new("version");
        let applied_at = Alias::new("applied_at");
        database
            .execute(
                &Table::create()
                    .table(history.clone())
                    .col(
                        ColumnDef::new(version.clone())
                            .text()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(applied_at.clone()).big_integer().not_null())
                    .to_owned(),
            )
            .await
            .unwrap();
        database
            .execute(
                &Query::insert()
                    .into_table(history)
                    .columns([version, applied_at])
                    .values_panic([(*migration).into(), 0_i64.into()])
                    .to_owned(),
            )
            .await
            .unwrap();
    }
    database.close().await.unwrap();
}

async fn assert_refused_directory_unchanged(directory: &Path, database_url: Option<String>) {
    let data = directory.join("data");
    let config = executable_config(directory, &data, database_url.clone()).await;
    let users = directory.join("users.json");
    let valid_users = fs::read(&users).unwrap();
    for contents in [
        Some(valid_users.as_slice()),
        Some(b"[]".as_slice()),
        Some(b"[invalid JSON".as_slice()),
        None,
    ] {
        if let Some(contents) = contents {
            fs::write(&users, contents).unwrap();
        } else {
            fs::remove_file(&users).unwrap();
        }
        assert_earlier_release_refusal(&config, &data, database_url.as_deref()).await;
    }
}

async fn assert_earlier_release_refusal(config: &Path, data: &Path, database_url: Option<&str>) {
    let before = directory_contents(data);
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
    assert_earlier_release_message(&error, data, database_url);
    assert_no_ready_log(&output.stdout);
    let after = directory_contents(data);
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    for (path, bytes) in before {
        assert!(after[&path] == bytes, "{} changed", path.display());
    }
}

fn assert_earlier_release_message(error: &str, data: &Path, database_url: Option<&str>) {
    let expected = if let Some(database_url) = database_url {
        let url = Url::parse(database_url).unwrap();
        let password = url
            .password()
            .expect("test database URL must contain a password");
        assert!(
            !error.contains(password),
            "Startup error exposes the database password"
        );
        assert!(
            !error.contains(database_url),
            "Startup error exposes the database URL"
        );
        format!(
            "Postgres database {} was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts.",
            url.path().trim_start_matches('/')
        )
    } else {
        assert!(
            !error.contains(&data.display().to_string()),
            "SQLite path leaked"
        );
        "The SQLite database selected by database_url was written by an earlier release. Start with an empty SQLite database; the users file recreates the accounts.".to_owned()
    };
    assert!(
        error.contains(&expected),
        "Startup refusal must identify the earlier database and its empty replacement"
    );
}

fn directory_contents(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut contents = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = PathBuf::from(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            contents.insert(name.clone(), Vec::new());
            for (child, bytes) in directory_contents(&entry.path()) {
                contents.insert(name.join(child), bytes);
            }
        } else {
            contents.insert(name, fs::read(entry.path()).unwrap());
        }
    }
    contents
}

async fn executable_config(directory: &Path, data: &Path, database_url: Option<String>) -> PathBuf {
    let users = directory.join("users.json");
    write_users(&users, &[(TEST_USERNAME, TEST_PASSWORD)]).await;
    let config = directory.join("server.json");
    fs::write(
        &config,
        json!({
            "listen_address": "127.0.0.1:0",
            "internal_listen_address": "127.0.0.1:0",
            "render_listen_address": "127.0.0.1:0",
            "bases": {"web":"http://127.0.0.1:8080"},
            "users_file": users,
            "server_admins": [{"name": TEST_USERNAME, "username": TEST_USERNAME}],
            "data_directory": data,
            "database_url": database_url.unwrap_or_else(|| format!("sqlite:{}", data.join("lorebay.sqlite3").display())),
            "org": {"name":"Team", "slug":"team"},
            "identity": {"hash_key": Server::TEST_HASH_KEY},
        })
        .to_string(),
    )
    .unwrap();
    config
}

async fn start_executable(config: &Path) -> (Child, Vec<Value>) {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "umask 022; exec \"$0\" --config \"$1\""])
        .arg(env!("CARGO_BIN_EXE_lorebayd"))
        .arg(config)
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut logs = Vec::new();
    let address = timeout(STARTUP_TIMEOUT, async {
        let mut lines = BufReader::new(child.stdout.as_mut().unwrap()).lines();
        loop {
            let line = lines
                .next_line()
                .await
                .unwrap()
                .expect("server stopped before listening");
            let entry: Value = serde_json::from_str(&line).unwrap();
            let address = entry["fields"]["listen_address"]
                .as_str()
                .or_else(|| entry["fields"]["internal_listen_address"].as_str())
                .map(str::to_owned);
            logs.push(entry);
            if let Some(address) = address {
                break address;
            }
        }
    })
    .await
    .unwrap();
    let response = Client::builder()
        .no_proxy()
        .timeout(TEST_TIMEOUT)
        .build()
        .unwrap()
        .get(format!("http://{address}/readyz"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    (child, logs)
}

async fn stop_executable(child: &mut Child) {
    let status = Command::new("/bin/kill")
        .arg("-TERM")
        .arg(child.id().unwrap().to_string())
        .status()
        .await
        .unwrap();
    assert!(status.success());
    assert!(
        timeout(TEST_TIMEOUT, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

async fn connect_without_foreign_keys(path: &Path) -> DatabaseConnection {
    sqlite_database(path).await
}

mod database;

#[tokio::test]
async fn startup_refuses_empty_users_file() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    fs::write(directory.path().join("users.json"), "[]").unwrap();
    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(config)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("invalid configuration key users_file"),
        "{error}"
    );
    assert!(error.contains("at least one user"), "{error}");
    assert_no_ready_log(&output.stdout);
    assert!(!data.join("keys").exists());
}

#[tokio::test]
async fn start_refuses_a_configuration_with_no_server_admin() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings.as_object_mut().unwrap().remove("server_admins");
    let output = refused_config(&config, &settings).await;
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("This Lorebay server needs at least one Server admin in its configuration."),
        "{error}"
    );
    assert!(!data.exists());
}

#[tokio::test]
async fn start_refuses_a_server_admin_the_users_file_does_not_hold() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["server_admins"] = json!([{"name": "Dana Kim", "username": "dana"}]);
    let output = refused_config(&config, &settings).await;
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("Server admin Dana Kim (dana) is not in users_file"),
        "{error}"
    );
    assert!(!data.join("keys").exists());
}

#[tokio::test]
async fn start_refuses_invalid_server_admin() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    for entry in [
        json!([{"name": "", "username": "alice"}]),
        json!([{"name": " Alice", "username": "alice"}]),
        json!([{"name": "Alice", "username": ""}]),
        json!([{"name": "Alice", "username": "alice "}]),
        json!([{"name": "Alice", "username": "al\0ice"}]),
    ] {
        settings["server_admins"] = entry;
        let output = refused_config(&config, &settings).await;
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("server_admins"));
        assert!(!data.exists());
    }
}

#[tokio::test]
async fn startup_accepts_split_web_and_api_origins() {
    let web = "https://lorebay.test";
    let api = "https://api.lorebay.test/v2";
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["bases"] = json!({"web":web,"api":api});
    settings["release"] = json!({"oauth":true});
    fs::write(&config, settings.to_string()).unwrap();
    let (mut child, _) = start_executable(&config).await;
    stop_executable(&mut child).await;
}

#[tokio::test]
async fn startup_refuses_invalid_org_name() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    for name in [String::new(), "   ".to_owned(), "a".repeat(257)] {
        settings["org"]["name"] = json!(name);
        let output = refused_config(&config, &settings).await;
        assert!(String::from_utf8_lossy(&output.stderr).contains("org.name"));
        assert!(!data.exists());
    }
}

#[tokio::test]
async fn startup_refuses_transient_database_url() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    for url in [
        "sqlite::memory:",
        "sqlite://:memory:",
        "sqlite:",
        "sqlite:file:",
        "sqlite:transient?mode=memory",
        "sqlite:transient?vfs=memdb",
        "sqlite:file:transient?mode=memory",
        "sqlite:file:transient%3Fmode=memory",
        "sqlite:file:transient%3Fvfs=memdb",
        "sqlite:file::memory:",
        "sqlite:file:transient%3Fm%256Fde=mem%256Fry",
    ] {
        settings["database_url"] = json!(url);
        let output = refused_config(&config, &settings).await;
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("database_url"), "{url}: {error}");
        assert!(error.contains("persistent database"), "{url}: {error}");
        assert!(!data.exists());
    }
}

#[tokio::test]
async fn startup_refuses_reserved_org_slug() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    for (index, slug) in [
        "a",
        "ab",
        "home",
        "inbox",
        "feed",
        "agents",
        "settings",
        "login",
        "api",
        "pricing",
        "account",
        "account-deleted",
        "invitations",
        "notifications",
        "sign-in",
        "sign-up",
        "forgot-password",
        "auth",
        "privacy",
        "terms",
        "healthz",
        "readyz",
    ]
    .into_iter()
    .enumerate()
    {
        let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        if index % 2 == 0 {
            settings["org"]["slug"] = json!(slug);
        } else {
            settings["org"].as_object_mut().unwrap().remove("slug");
        }
        fs::write(&config, settings.to_string()).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
        command
            .arg("--config")
            .arg(&config)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2");
        if index % 2 != 0 {
            command.env("LOREBAY__ORG__SLUG", slug);
        }
        let output = timeout(TEST_TIMEOUT, command.output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{slug}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("org.slug"), "{slug}: {error}");
        assert_no_ready_log(&output.stdout);
    }
    assert!(!data.exists());
}

mod migrations;

fn assert_no_ready_log(output: &[u8]) {
    for line in String::from_utf8_lossy(output).lines() {
        if let Ok(entry) = serde_json::from_str::<Value>(line) {
            assert!(
                !(entry["fields"]["message"] == "ready"
                    && entry["target"]
                        .as_str()
                        .is_some_and(|target| target.starts_with("lorebay_server"))),
                "server logged ready before refusing startup"
            );
        }
    }
}

#[tokio::test]
async fn startup_refuses_missing_required_key_naming_it() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings.as_object_mut().unwrap().remove("database_url");
    let output = refused_config(&config, &settings).await;
    assert!(String::from_utf8_lossy(&output.stderr).contains("database_url"));
    assert!(!data.exists());
    settings["database_url"] = json!(format!("sqlite:{}", data.join("lorebay.sqlite3").display()));
    for key in [None, Some("not-a-valid-secret-key")] {
        settings["identity"] = key.map_or_else(|| json!({}), |key| json!({"hash_key": key}));
        let output = refused_config(&config, &settings).await;
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(diagnostic.contains("identity.hash_key"));
        if let Some(key) = key {
            assert!(!diagnostic.contains(key));
        }
        assert!(!data.exists());
    }
}

#[tokio::test]
async fn unknown_config_key_fails_startup_with_its_key() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["identity"] = json!({"unknown": true});
    let output = refused_config(&config, &settings).await;
    assert!(String::from_utf8_lossy(&output.stderr).contains("identity.unknown"));
    assert!(!data.exists());
}

#[tokio::test]
async fn startup_refuses_users_file_without_bootstrap_org() {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, None).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["org"] = json!({"bootstrap": false});
    let output = refused_config(&config, &settings).await;
    assert!(String::from_utf8_lossy(&output.stderr).contains("users_file"));
    assert!(!data.exists());
    settings.as_object_mut().unwrap().remove("users_file");
    fs::write(&config, settings.to_string()).unwrap();
    let (mut child, _) = start_executable(&config).await;
    stop_executable(&mut child).await;
}

async fn refused_config(config: &Path, settings: &Value) -> Output {
    fs::write(config, settings.to_string()).unwrap();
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
    assert!(!output.status.success());
    assert_no_ready_log(&output.stdout);
    output
}

mod jobs;

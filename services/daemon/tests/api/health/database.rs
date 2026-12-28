use std::fs;
use std::net::TcpListener;

use serde_json::json;
use tempfile::TempDir;

use tokio::process::Command;

use tokio::time::timeout;

use crate::helpers::TEST_TIMEOUT;

use super::executable_config;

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

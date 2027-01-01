use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use anyhow::Result;
use lorebay_testkit::TEST_HASH_KEY;
use lorebay_testkit::mailpit::{Mailpit, PASSWORD, USERNAME, mailpit};
use serde_json::json;
use tempfile::TempDir;
use tokio::process::Command;
use uuid::Uuid;

#[tokio::test]
async fn email_test_refuses_wrong_password_without_exposing_it() -> Result<()> {
    let mailpit = mailpit().await?;
    let directory = TempDir::new()?;
    let config = write_config(directory.path(), &mailpit)?;
    let password = "wrong SMTP password";
    let output = run(&config, "dana@example.test", password).await?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Error: The mail provider refused the user name or password.\n"
    );
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains(password));
    }
    assert!(
        !directory.path().join("data").exists(),
        "testing email must not open the database or create the data directory"
    );
    Ok(())
}

#[tokio::test]
async fn email_test_sends_rendered_message_without_opening_database() -> Result<()> {
    let mailpit = mailpit().await?;
    let directory = TempDir::new()?;
    let config = write_config(directory.path(), &mailpit)?;
    let to = format!("dana-{}@example.test", Uuid::now_v7());
    let output = run(&config, &to, PASSWORD).await?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("Email works. A test message went to {to}.\n")
    );
    assert!(output.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&output.stdout).contains(PASSWORD));
    let message = mailpit.message(&to).await?;
    assert_eq!(message["Subject"], "Your Lorebay email test arrived");
    assert!(
        message["Text"]
            .as_str()
            .unwrap()
            .contains("Your mail provider accepted this message from Lorebay.")
    );
    assert!(message["HTML"].as_str().unwrap().contains("cid:"));
    assert!(!directory.path().join("data").exists());
    Ok(())
}

fn write_config(directory: &Path, mailpit: &Mailpit) -> Result<PathBuf> {
    let config = directory.join("server.json");
    fs::write(
        &config,
        json!({
            "database_url": format!("sqlite:{}", directory.join("data/database.sqlite3").display()),
            "data_directory": directory.join("data"),
            "identity": {"hash_key": TEST_HASH_KEY},
            "org": {"bootstrap": false},
            "notifier": {
                "adapter": "smtp",
                "smtp_server": mailpit.smtp_server(),
                "smtp_username": USERNAME,
                "security_from": "security@example.test"
            }
        })
        .to_string(),
    )?;
    Ok(config)
}

async fn run(config: &Path, to: &str, password: &str) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_lorebayd"))
        .args(["email", "test", "--to", to, "--config"])
        .arg(config)
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .env("LOREBAY__NOTIFIER__SMTP_PASSWORD", password)
        .kill_on_drop(true)
        .output()
        .await?)
}

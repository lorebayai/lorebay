use std::process::{Output, Stdio};

use serde_json::Value;
use tokio::process::Command;
use tokio::time::timeout;

use super::WAIT;

pub const AGENT_FILE_BYTES: &str = "Scenario file\n";

pub async fn run_list_hint(home: &super::CliHome, hint: &str) -> Output {
    let arguments = hint
        .trim_end()
        .strip_prefix("Next page: ")
        .unwrap_or(hint.trim_end())
        .strip_prefix("lorebay ")
        .unwrap();
    timeout(
        WAIT,
        Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("exec \"$TASK_CLI\" {arguments}"))
            .env_clear()
            .env("TASK_CLI", env!("CARGO_BIN_EXE_lorebay"))
            .env("HOME", home.directory.path().join("home"))
            .env("LOREBAY_HOME", home.home())
            .current_dir(home.directory.path())
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap()
}

pub fn assert_task_error(output: &Output, mode: &str, code: &str) {
    let exit = if code == "validation.failed" { 2 } else { 4 };
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["exit_code"], exit);
        assert!(
            error["detail"]
                .as_str()
                .is_some_and(|detail| !detail.is_empty())
        );
        if code == "validation.failed" {
            assert!(!error["errors"].as_array().unwrap().is_empty());
        }
    } else {
        let text = String::from_utf8_lossy(&output.stderr);
        if code == "validation.failed" {
            assert!(!text.trim().is_empty());
            assert!(!text.starts_with("Some values in this call aren't valid."));
        } else {
            assert!(text.starts_with("It doesn't exist or you don't have access."));
        }
    }
}

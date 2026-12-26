use std::process::Stdio;

use anyhow::Result;
use serde_json::Value;
use tempfile::tempdir;
use tokio::process::Command;
use tokio::time::timeout;

use crate::helpers::WAIT;

#[tokio::test]
async fn opaque_options_accept_hyphen_leading_values() -> Result<()> {
    let directory = tempdir()?;
    let mut observed = Vec::new();
    for mut arguments in [
        vec![
            "task",
            "outline",
            "T-1",
            "--revision",
            "-m-example-revision",
        ],
        vec!["task", "list", "--after", "-cursor"],
        vec!["task", "show", "T-1", "--results", "--after", "--cursor"],
        vec!["task", "outline", "T-1", "--part", "-cursor"],
        vec!["task", "show", "T-1", "--after", "-cursor"],
    ] {
        arguments.push("--json");
        let output = timeout(
            WAIT,
            Command::new(env!("CARGO_BIN_EXE_lorebay"))
                .args(arguments)
                .env_clear()
                .env("HOME", directory.path())
                .env("LOREBAY_HOME", directory.path().join("cli"))
                .current_dir(directory.path())
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await??;
        let error: Value = serde_json::from_slice(&output.stderr)?;
        observed.push((output.status.code(), error["code"].clone()));
        assert!(output.stdout.is_empty());
    }
    assert_eq!(
        observed,
        [
            (Some(3), Value::from("cli.login_required")),
            (Some(3), Value::from("cli.login_required")),
            (Some(3), Value::from("cli.login_required")),
            (Some(2), Value::from("cli.usage")),
            (Some(2), Value::from("cli.usage")),
        ]
    );
    Ok(())
}

use std::process::{Output, Stdio};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::{Server, WAIT, assert_success, body};

pub fn assert_cancelled(output: &Output, mode: &str, target: &str) {
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    assert!(stderr.starts_with("Delete "));
    assert!(stderr.contains(target));
    assert!(stderr.contains("? [y/N]\n"));
    assert_eq!(stderr.lines().count(), 2);
    if mode == "json" {
        let error: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        assert_eq!(error["code"], "cli.cancelled");
    } else {
        assert!(stderr.ends_with("Operation cancelled.\n"));
    }
}

pub fn assert_deletion(output: &Output, mode: &str, message: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    if mode == "json" {
        assert_eq!(body(output), json!({"data": null, "meta": {}}));
    } else {
        assert_eq!(output.stdout, format!("{message}\n").as_bytes());
    }
}

pub async fn piped_yes(server: &Server, arguments: &[&str]) -> Output {
    let mut child = server.cli(arguments).stdin(Stdio::piped()).spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(b"yes\n").await;
    timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

use std::process::{Output, Stdio};

use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::{Server, WAIT};

pub fn assert_cancelled(output: &Output, mode: &str) {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr.clone()).unwrap();
    assert_eq!(stderr.lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(error["code"], "cli.cancelled");
        assert_eq!(
            error["detail"],
            "This needs confirming. Run it again with --yes."
        );
    } else {
        assert!(stderr.ends_with("This needs confirming. Run it again with --yes.\n"));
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

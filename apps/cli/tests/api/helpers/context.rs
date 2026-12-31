use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use chrono::{DateTime, FixedOffset};
use lorebay_types::sha256_hex;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::{
    CREDENTIALS_FILE, CliHome, WAIT, assert_private_credentials, assert_success, body,
    content_input,
};

async fn run_with_tz(home: &CliHome, tz: &str, arguments: &[&str]) -> Output {
    timeout(WAIT, home.cli(arguments).env("TZ", tz).output())
        .await
        .unwrap()
        .unwrap()
}

pub async fn run_in_home(
    cli_home: &CliHome,
    home: &Path,
    arguments: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> Output {
    let mut command = cli_home.cli(arguments);
    command.env("LOREBAY_HOME", home);
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if let Some(bytes) = stdin_bytes {
        child.stdin.take().unwrap().write_all(bytes).await.unwrap();
    }
    timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

pub fn clear_cached_spaces(home: &CliHome) {
    let mut saved = home.credentials();
    saved["spaces"] = json!([]);
    home.save_credentials(&saved);
}

pub fn assert_json_error(output: &Output, exit_code: i32, code: &str) -> Value {
    assert_eq!(output.status.code(), Some(exit_code));
    assert!(output.stdout.is_empty());
    let parsed: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(parsed["code"], code);
    assert_eq!(parsed["exit_code"], exit_code);
    parsed
}

pub async fn assert_set_stdin_and_file(home: &CliHome, space: &str, rev: &str) {
    let stdin_args = [
        "context",
        "set",
        "--space",
        space,
        "--revision",
        rev,
        "--body-file",
        "-",
    ];
    assert_success(&content_input(home, &stdin_args, b"Line 1\nLine 2").await);
    let rev2 = body(
        &home
            .run(&["context", "show", "--space", space, "--json"])
            .await,
    )["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let file = home.directory.path().join("note.txt");
    fs::write(&file, "Line 1\nLine 2").unwrap();
    let file_args = [
        "context",
        "set",
        "--space",
        space,
        "--revision",
        &rev2,
        "--body-file",
        file.to_str().unwrap(),
    ];
    let unchanged = home.run(&file_args).await;
    assert_success(&unchanged);
    assert!(
        String::from_utf8_lossy(&unchanged.stdout)
            .contains("Personal context unchanged in Annual plans.")
    );
}

pub async fn assert_tz_display(home: &CliHome, space: &str) {
    let updated_at = body(
        &home
            .run(&["context", "show", "--space", space, "--json"])
            .await,
    )["updated_at"]
        .as_str()
        .unwrap()
        .to_owned();
    let utc = run_with_tz(home, "UTC", &["context", "show", "--space", space]).await;
    let plus2 = run_with_tz(home, "UTC-2", &["context", "show", "--space", space]).await;
    assert!(String::from_utf8_lossy(&utc.stdout).contains(&format_offset_time(&updated_at, 0)));
    assert!(
        String::from_utf8_lossy(&plus2.stdout).contains(&format_offset_time(&updated_at, 7200))
    );
}

pub async fn assert_set_exit_8_replay(
    home: &CliHome,
    space: &str,
    rev: &str,
    extra: &[&str],
    (stdin, secret_text): (Option<&[u8]>, &str),
) -> String {
    let mut args = vec!["context", "set", "--space", space, "--revision", rev];
    args.extend_from_slice(extra);
    let lost = match stdin {
        Some(bytes) => content_input(home, &args, bytes).await,
        None => home.run(&args).await,
    };
    assert_eq!(lost.status.code(), Some(8));
    assert_private_credentials(home);
    let raw = fs::read_to_string(home.home().join(CREDENTIALS_FILE)).unwrap();
    assert!(!raw.contains(secret_text));
    assert!(!raw.contains(&sha256_hex(secret_text)));
    assert!(!raw.contains("secret-path.txt"));
    assert!(!raw.contains("--text"));
    assert!(!raw.contains("--body-file"));
    assert_eq!(
        home.credentials()["private_pending"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let rerun = home
        .run(&[
            "context",
            "set",
            "--space",
            space,
            "--revision",
            rev,
            "--text",
            "Changed rerun",
        ])
        .await;
    assert_success(&rerun);
    assert_eq!(
        rerun.stdout,
        b"Already recorded. Read Personal context again.\n"
    );
    assert!(
        home.credentials()["private_pending"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    body(
        &home
            .run(&["context", "show", "--space", space, "--json"])
            .await,
    )["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub fn propose_knowledge_args<'a>(
    space: &'a str,
    rev: &'a str,
    (lines, path, summary): (&'a str, &'a str, &'a str),
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec![
        "context",
        "propose-knowledge",
        "--lines",
        lines,
        "--path",
        path,
        "--summary",
        summary,
        "--space",
        space,
        "--revision",
        rev,
    ];
    args.extend_from_slice(extra);
    args
}

fn format_offset_time(rfc3339: &str, east_seconds: i32) -> String {
    let parsed = DateTime::parse_from_rfc3339(rfc3339).unwrap();
    let offset = FixedOffset::east_opt(east_seconds).unwrap();
    parsed
        .with_timezone(&offset)
        .format("%b %-d, %-I:%M %p")
        .to_string()
}

pub fn stdout_json_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect()
}

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use serde_json::Value;

use super::{CREDENTIALS_FILE, CliHome};

pub async fn assert_usage_lines(home: &CliHome, arguments: &[&str], output: &Output) {
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("\n\nUsage:"), "{text}");
    assert!(!text.contains("\\n"), "{text}");
    let mut json_args = arguments.to_vec();
    json_args.push("--json");
    let json_output = home.run(&json_args).await;
    assert_eq!(json_output.status.code(), Some(2));
    assert!(json_output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&json_output.stderr).unwrap();
    assert_eq!(error["code"], "cli.usage");
    assert_eq!(error["exit_code"], 2);
    let detail = error["detail"].as_str().unwrap();
    let json_usage = detail
        .lines()
        .find(|line| line.starts_with("Usage:"))
        .unwrap()
        .replace(" --json", "");
    let human_usage = text
        .lines()
        .find(|line| line.starts_with("Usage:"))
        .unwrap();
    assert_eq!(json_usage, human_usage);
}

pub fn list_items(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|item| item.get("next").is_none())
        .collect()
}

pub fn next_command(output: &Output) -> Option<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|value| value["next"].as_str().map(str::to_owned))
}

pub fn assert_private_credentials(home: &CliHome) {
    assert_eq!(
        fs::metadata(home.home()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(home.home().join(CREDENTIALS_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

pub fn output_args<'a>(mode: &str, arguments: &[&'a str]) -> Vec<&'a str> {
    let mut args = arguments.to_vec();
    if mode == "json" {
        args.push("--json");
    }
    args
}

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use chrono::{DateTime, Local};
use serde_json::Value;

use super::{CREDENTIALS_FILE, Server, assert_success};

pub fn human_time(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(raw) => DateTime::parse_from_rfc3339(raw).map_or_else(
            |_| raw.clone(),
            |time| {
                time.with_timezone(&Local)
                    .format("%b %-d, %-I:%M %p")
                    .to_string()
            },
        ),
        value => value.to_string(),
    }
}

pub fn human_files(files: &Value) -> String {
    let mut rows = vec![
        "\n  Key\tName\tSize\tSummary\tAgent name\tCreated at\tCompleted at\tShort link".to_owned(),
    ];
    for file in files.as_array().unwrap() {
        rows.push(format!(
            "  {}\t{}\t{} bytes\t{}\t{}\t{}\t{}\t{}",
            file["key"].as_str().unwrap(),
            file["file_name"].as_str().unwrap(),
            file["size"],
            file["summary"].as_str().unwrap(),
            file["agent_name"].as_str().unwrap(),
            human_time(&file["created_at"]),
            human_time(&file["completed_at"]),
            file["short_link"].as_str().unwrap_or_default(),
        ));
    }
    rows.join("\n")
}

pub async fn assert_usage_lines(server: &Server, arguments: &[&str], output: &Output) {
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("\n\nUsage:"), "{text}");
    assert!(!text.contains("\\n"), "{text}");
    let mut json_args = arguments.to_vec();
    json_args.push("--json");
    let json_output = server.run(&json_args).await;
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

pub async fn assert_planned_task_output(server: &Server, space: &str, planned: &Value) {
    let output = server
        .run(&[
            "task",
            "show",
            planned["key"].as_str().unwrap(),
            "--space",
            space,
        ])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(&format!(
        "Created at: {}\n",
        human_time(&planned["created_at"])
    )));
    assert!(text.contains("Started at: \nEnded at: \n"));
    assert!(text.contains("Parent: T-1\n"));
    assert!(text.ends_with("Files: \n"));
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

pub fn assert_private_credentials(server: &Server) {
    assert_eq!(
        fs::metadata(server.home()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(server.home().join(CREDENTIALS_FILE))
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

use std::process::{Output, Stdio};

use reqwest::Method;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::time::timeout;

use super::{
    SECOND_USERNAME, Server, WAIT, assert_success, assert_usage, create_task, list_items,
    next_command, output_args, space_path, task_context, task_key,
};

pub const FILTER_AGENT: &str = "Filter agent 'home' /?#+%";
pub const FILTER_KEYWORD: &str = "needle 'quoted' %_\\ &?";

pub async fn filtered_tasks() -> (Server, String, String) {
    let (server, space, other) = task_context().await;
    let agent = server.agent(FILTER_AGENT).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "contributor",
            ])
            .await,
    );
    let teammate = server.agent_as(FILTER_AGENT, SECOND_USERNAME).await;
    create_filter_fixtures(&server, &space, &agent, &other, &teammate).await;
    let named = server
        .json(
            Method::GET,
            "/v1/namespaces/team/session-start",
            Value::Null,
            agent["access_token"].as_str(),
        )
        .await;
    let id = named["agent"]["id"].as_str().unwrap().to_owned();
    (server, space, id)
}

pub async fn assert_filtered_pages(server: &Server, space: &str, filters: &[&str], mode: &str) {
    let mut arguments = vec!["task", "list", "--space", space];
    arguments.extend(filters);
    let first = server.run(&output_args(mode, &arguments)).await;
    assert_success(&first);
    let keys: Vec<_> = (11..=30).rev().map(task_key).collect();
    let first_footer = (mode != "json").then_some("\nworking: 20 of 26 shown.\n");
    assert_eq!(page_keys(&first, mode, first_footer), keys);
    let hint = if mode == "json" {
        assert!(first.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&first.stdout).contains("shown."));
        next_command(&first).unwrap()
    } else {
        String::from_utf8(first.stderr.clone())
            .unwrap()
            .trim()
            .strip_prefix("Next page: ")
            .unwrap()
            .to_owned()
    };
    assert!(hint.starts_with(&format!("lorebay task list --space 'team/{space}'")));
    for flag in filters.iter().filter(|value| value.starts_with("--")) {
        assert!(hint.contains(flag));
    }
    assert!(hint.contains(" --after "));
    assert_eq!(hint.ends_with(" --json"), mode == "json");
    let last = run_list_hint(server, &hint).await;
    assert_success(&last);
    assert!(last.stderr.is_empty());
    assert!(next_command(&last).is_none());
    assert!(!String::from_utf8_lossy(&last.stdout).contains("shown."));
    assert_eq!(
        page_keys(&last, mode, None),
        [10, 9, 8, 3, 2, 1].map(task_key)
    );
}

pub async fn assert_filter_errors(server: &mut Server, space: &str) {
    for (flag, value) in [("--person", SECOND_USERNAME), ("--state", "canceled")] {
        let empty = server
            .run(&[
                "task", "list", "--space", space, "--own", flag, value, "--json",
            ])
            .await;
        assert_success(&empty);
        assert!(empty.stdout.is_empty());
        assert!(empty.stderr.is_empty());
    }
    server.stop();
    for status in ["unknown", "in-progress"] {
        let refused = server
            .run(&[
                "task", "list", "--space", space, "--state", status, "--json",
            ])
            .await;
        assert_usage(&refused);
    }
    for filters in [&["--own-open"][..], &["--own-open", "--own"]] {
        let mut args = vec!["task", "list", "--space", space, "--json"];
        args.extend(filters);
        assert_usage(&server.run(&args).await);
    }
    let help = server.run(&["task", "list", "--help"]).await;
    assert_success(&help);
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.split_whitespace().any(|word| word == "--own"));
    assert!(!help.contains("--own-open"));
}

pub async fn run_list_hint(server: &Server, hint: &str) -> Output {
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
            .env("HOME", server.directory.path().join("home"))
            .env("LOREBAY_HOME", server.home())
            .current_dir(server.directory.path())
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap()
}

async fn create_filter_fixtures(
    server: &Server,
    space: &str,
    agent: &Value,
    other: &Value,
    teammate: &Value,
) {
    for (index, (tokens, title)) in [
        (agent, "First task"),
        (agent, FILTER_KEYWORD),
        (agent, FILTER_KEYWORD),
        (other, FILTER_KEYWORD),
        (agent, "Different text"),
        (agent, FILTER_KEYWORD),
        (teammate, FILTER_KEYWORD),
    ]
    .into_iter()
    .enumerate()
    {
        let task = create_task(server, space, tokens, title).await;
        if index == 0 || index == 5 {
            let changes = if index == 0 {
                json!({"result": {"headline": FILTER_KEYWORD}})
            } else {
                json!({"reason":{"code":"not_needed","words":"Fixture complete"}})
            };
            let id = task["task_id"].as_str().unwrap();
            server
                .json(
                    if index == 0 {
                        Method::PATCH
                    } else {
                        Method::POST
                    },
                    &format!(
                        "{}/tasks/{id}{}",
                        space_path(space),
                        if index == 0 { "" } else { "/cancel" }
                    ),
                    changes,
                    tokens["access_token"].as_str(),
                )
                .await;
        }
    }
    for _ in 8..=30 {
        create_task(server, space, agent, FILTER_KEYWORD).await;
    }
}

fn page_keys(output: &Output, mode: &str, expected_footer: Option<&str>) -> Vec<String> {
    if mode == "json" {
        return list_items(output)
            .iter()
            .map(|task| task["key"].as_str().unwrap().to_owned())
            .collect();
    }
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    let body = expected_footer.map_or(text.as_str(), |footer| text.strip_suffix(footer).unwrap());
    body.lines()
        .skip(1)
        .map(|line| line.split('\t').nth(1).unwrap().to_owned())
        .collect()
}

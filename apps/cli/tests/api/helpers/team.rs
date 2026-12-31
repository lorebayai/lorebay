use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::process::Output;
use tokio::process::{Child, Command};
use tokio::time::timeout;

use serde_json::{Value, json};

use super::{
    SECOND_USERNAME, Server, assert_success, body, list_items, next_command, output_args,
    run_list_hint,
};

pub async fn team() -> Server {
    let server = Server::signed_in().await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    server
}

pub async fn run_confirmed_with_preview(server: &Server, args: &[&str]) -> (Output, Output) {
    let mut preview_args = args.to_vec();
    if !preview_args.contains(&"--yes") {
        preview_args.push("--yes");
    }
    let preview = server.run(&preview_args).await;
    assert_eq!(
        preview.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let confirmation = if preview_args.contains(&"--json") {
        let problem: Value = serde_json::from_slice(&preview.stderr).unwrap();
        problem["confirmation"].as_str().unwrap().to_owned()
    } else {
        let text = String::from_utf8_lossy(&preview.stderr);
        text.split("Confirm with --confirmation ")
            .nth(1)
            .and_then(|tail| tail.split_whitespace().next())
            .unwrap()
            .to_owned()
    };
    let mut confirm_args = preview_args;
    confirm_args.extend(["--confirmation", &confirmation]);
    let confirmed = server.run(&confirm_args).await;
    (preview, confirmed)
}

pub async fn run_confirmed(server: &Server, args: &[&str]) -> Output {
    run_confirmed_with_preview(server, args).await.1
}

pub async fn create(server: &Server, name: &str) -> String {
    let output = server.run(&["space", "create", name, "--json"]).await;
    assert_success(&output);
    let body = body(&output);
    assert_eq!(body["outcome"], "done");
    assert_eq!(body["name"], name);
    assert!(body["about"].is_null());
    assert_eq!(body["role"], "owner");
    body["slug"].as_str().unwrap().to_owned()
}

pub fn assert_space_member(output: &Output, mode: &str, role: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    if mode == "json" {
        let mut actual = body(output);
        let person_id = actual
            .as_object_mut()
            .and_then(|map| map.remove("person_id"))
            .unwrap();
        assert!(
            person_id
                .as_str()
                .and_then(|id| uuid::Uuid::parse_str(id).ok())
                .is_some(),
            "{person_id}"
        );
        assert_eq!(
            actual,
            json!({"outcome":"done", "type": "human", "username": SECOND_USERNAME, "name":SECOND_USERNAME, "role": role, "space_role_cap":null, "through_reach":false})
        );
    } else {
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("Type\tUsername\tAgent name\tRole\nhuman\t{SECOND_USERNAME}\t\t{role}\n")
        );
    }
}

pub async fn pages(
    server: &Server,
    command: &[&str],
    field: &str,
    expected: &[&str],
) -> Vec<Value> {
    for mode in ["human", "json"] {
        let output = server.run(&output_args(mode, command)).await;
        assert_success(&output);
        let mut items = if mode == "json" {
            list_items(&output)
        } else {
            Vec::new()
        };
        let hint = if mode == "json" {
            assert!(output.stderr.is_empty());
            next_command(&output).unwrap()
        } else {
            let human = String::from_utf8_lossy(&output.stdout);
            assert_eq!(human.lines().count(), 26);
            for expected in &expected[..25] {
                assert!(human.contains(expected));
            }
            String::from_utf8(output.stderr.clone())
                .unwrap()
                .trim()
                .strip_prefix("Next page: ")
                .unwrap()
                .to_owned()
        };
        assert!(hint.starts_with(&format!("lorebay {} {}", command[0], command[1])));
        assert!(hint.contains(" --after "));
        assert_eq!(hint.ends_with(" --json"), mode == "json");
        assert!(hint.contains("'team"));
        let last = run_list_hint(server, &hint).await;
        assert_success(&last);
        assert!(last.stderr.is_empty());
        assert!(next_command(&last).is_none());
        if mode == "json" {
            assert_eq!(items.len(), 25);
            items.extend(list_items(&last));
            let values: Vec<_> = items
                .iter()
                .map(|item| item[field].as_str().unwrap())
                .collect();
            assert_eq!(values, expected);
            return items;
        }
        let text = String::from_utf8_lossy(&last.stdout);
        assert_eq!(text.lines().count(), expected.len() - 25 + 1);
        for expected in &expected[25..] {
            assert!(text.contains(expected));
        }
    }
    Vec::new()
}

pub async fn assert_removed(server: &Server, space: &str) {
    let roster = server
        .run(&["member", "list", "--space", space, "--json"])
        .await;
    assert_success(&roster);
    let items = list_items(&roster);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["person"]["username"], server.username);
    assert_eq!(items[0]["role"], "owner");
    assert_eq!(items[0]["agents"], json!([]));
    let spaces = server
        .run_as(SECOND_USERNAME, &["space", "list", "--json"])
        .await;
    assert_success(&spaces);
    assert!(list_items(&spaces).is_empty());
    assert!(spaces.stdout.is_empty());
}

pub fn assert_usage(output: &Output) {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "cli.usage");
}

pub fn assert_removal(preview: &Output, removed: &Output, mode: &str) {
    assert_eq!(preview.status.code(), Some(2));
    assert_success(removed);
    if mode == "json" {
        let problem: Value = serde_json::from_slice(&preview.stderr).unwrap();
        assert!(problem["preview"].as_array().unwrap().len() >= 2);
        assert_eq!(body(removed), json!({"outcome":"done"}));
    } else {
        let preview_text = String::from_utf8_lossy(&preview.stderr);
        assert!(preview_text.contains("loses access"), "{preview_text}");
        assert!(
            preview_text.contains("work stays marked as theirs"),
            "{preview_text}"
        );
        assert_eq!(removed.stdout, b"Member removed.\n");
    }
}

pub fn path_commands(segment: &str) -> Vec<Vec<&str>> {
    vec![
        vec!["space", "show", segment],
        vec!["file", "download", "F-1", "--space", segment],
        vec!["file", "download", segment, "--space", "team"],
        vec!["file", "list", "--space", segment],
        vec!["file", "show", "F-1", "--space", segment],
        vec!["file", "show", segment, "--space", "team"],
        vec!["namespace", "show", segment],
        vec!["knowledge", "show", segment, "--space", "team"],
        vec!["knowledge", "list", "--space", segment],
        vec!["request", "show", segment, "--space", "team"],
        vec!["request", "list", "--space", segment],
        vec!["task", "list", "--space", segment],
        vec!["task", "show", "T-1", "--space", segment],
        vec!["task", "show", segment, "--space", "team"],
        vec![
            "task", "cancel", "task-id", "--space", segment, "--reason", "Stopped",
        ],
        vec![
            "task", "cancel", segment, "--space", "team", "--reason", "Stopped",
        ],
        vec!["task", "outline", "T-1", "--space", segment],
        vec!["task", "outline", segment, "--space", "team"],
        vec!["task", "history", "T-1", "--space", segment],
        vec!["task", "history", segment, "--space", "team"],
        vec!["space", "change", segment, "--name", "Unchanged"],
        vec!["member", "list", "--space", segment],
        vec![
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            segment,
            "--role",
            "viewer",
        ],
        vec![
            "member",
            "change",
            SECOND_USERNAME,
            "--space",
            segment,
            "--role",
            "viewer",
        ],
        vec!["member", "remove", SECOND_USERNAME, "--space", segment],
        vec![
            "member", "change", segment, "--space", "team", "--role", "viewer",
        ],
        vec!["person", "change", segment, "--name", "Unchanged"],
        vec!["member", "remove", segment, "--space", "team"],
        vec!["agent", "disconnect", segment, "--yes"],
        vec!["agent", "disconnect", segment],
    ]
}

pub async fn terminal_answer(server: &Server, args: &[&str], answer: &[u8]) -> Output {
    use std::io::Write;
    let (child, mut master) = terminal(server, args);
    master.write_all(answer).unwrap();
    timeout(super::WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

/// A command at a terminal, with the end that types into it.
pub fn terminal(server: &Server, args: &[&str]) -> (Child, File) {
    at_terminal(server.cli(args))
}

pub fn at_terminal(mut command: Command) -> (Child, File) {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    use std::os::unix::ffi::OsStrExt;
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let name = ptsname(&master, Vec::new()).unwrap();
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .open(OsStr::from_bytes(name.to_bytes()))
        .unwrap();
    let child = command.stdin(slave).spawn().unwrap();
    (child, File::from(master))
}

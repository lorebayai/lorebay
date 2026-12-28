use crate::network::{LOSE_REQUEST_WRITE, Proxy};
use reqwest::Method;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::process::Output;
use std::sync::atomic::Ordering;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::timeout;

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    PASSWORD, SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, create,
    knowledge_context, list_items, space_path, task_context, team, terminal, terminal_answer,
};

#[tokio::test]
async fn goal_set_list_and_show_answer_as_the_web_api() {
    let (server, space) = knowledge_context().await;
    let empty = server.run(&["goal", "list", "--space", &space]).await;
    assert_success(&empty);
    assert!(String::from_utf8_lossy(&empty.stdout).contains("Set one with lorebay goal set."));
    let set = set(
        &server,
        &space,
        &[
            "--check",
            "10 partners live",
            "--check",
            "Support ready",
            "--budget",
            "$400",
        ],
    )
    .await;
    assert_success(&set);
    let text = String::from_utf8_lossy(&set.stdout);
    assert!(text.contains("G-1 · Launch the partner program · Active · "));
    assert!(text.contains(&format!("Work on G-1 in {space}: ")));
    let path = format!("{}/goals/G-1", space_path(&space));
    let goal = get(&server, &path).await;
    assert_eq!(goal["terms"]["budget"]["unit"], "usd");
    assert_eq!(goal["checks"][0]["kind"], "pass_fail");
    assert!(goal["checks"][0]["decider"].is_null());
    let list = server
        .run(&["goal", "list", "--space", &space, "--json"])
        .await;
    assert_success(&list);
    assert_eq!(
        json!(list_items(&list)),
        get(&server, &format!("{}/goals", space_path(&space))).await["items"]
    );
    let human = server.run(&["goal", "list", "--space", &space]).await;
    assert!(String::from_utf8_lossy(&human.stdout).contains("New · no agent yet"));
    let namespace = server.run(&["goal", "list", "--json"]).await;
    assert_success(&namespace);
    assert_eq!(
        json!(list_items(&namespace)),
        get(&server, "/v1/namespaces/team/goals").await["items"]
    );
    assert_goal_names(&server, &space, &goal).await;
    assert_json_error(
        &server.run(&["goal", "show", "G-1", "--json"]).await,
        2,
        "cli.usage",
    );
}

async fn assert_goal_names(server: &Server, space: &str, goal: &Value) {
    let space_id = goal["space"]["id"].as_str().unwrap_or_default();
    let human = server
        .run(&["goal", "show", "G-1", "--space", space_id])
        .await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("No agent is working on this yet."));
    assert!(text.contains(&format!(
        "Run lorebay space join-prompt team/{space} to connect an agent."
    )));
    let opened = server.run(&["open", &format!("team/{space}#G-1")]).await;
    assert_success(&opened);
    assert!(
        String::from_utf8_lossy(&opened.stdout)
            .contains("G-1 · Launch the partner program · Active · ")
    );
    let address = format!("{}/team/{space}/goals/G-1", server.url);
    for args in [
        vec!["goal", "show", "G-1", "--space", space, "--json"],
        vec![
            "goal",
            "show",
            goal["id"].as_str().unwrap_or_default(),
            "--space",
            space,
            "--json",
        ],
        vec!["goal", "show", &address, "--json"],
    ] {
        let output = server.run(&args).await;
        assert_success(&output);
        assert_eq!(body(&output), *goal);
    }
    let version = format!("{address}?v=1");
    let reference = format!("team/{space}#G-1");
    for named in [&version, &reference] {
        let shown = server.run(&["goal", "show", named, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown), *goal);
    }
    for named in [&address, &reference, &version] {
        let opened = server.run(&["open", named, "--json"]).await;
        assert_success(&opened);
        assert_eq!(body(&opened), *goal);
    }
}

async fn get(server: &Server, path: &str) -> Value {
    let credentials = server.credentials();
    server
        .json(
            Method::GET,
            path,
            json!(null),
            credentials["access_token"].as_str(),
        )
        .await
}

#[tokio::test]
async fn goal_list_refuses_display_name_without_space() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    for owner in ["Alice Smith", "alice_smith", "-alice", "alice-", ""] {
        let output = server
            .run(&["goal", "list", &format!("--owner={owner}"), "--json"])
            .await;
        assert_json_error(&output, 2, "cli.usage");
        assert!(String::from_utf8_lossy(&output.stderr).contains("Add --space"));
    }
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    for owner in [&server.username, goal["owner"]["id"].as_str().unwrap()] {
        let output = server
            .run(&["goal", "list", "--owner", owner, "--json"])
            .await;
        assert_success(&output);
        assert_eq!(list_items(&output)[0]["id"], goal["id"]);
    }
    let output = server
        .run(&[
            "goal",
            "list",
            "--space",
            &space,
            "--owner",
            &server.username.to_uppercase(),
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(list_items(&output)[0]["id"], goal["id"]);
}

#[tokio::test]
async fn goal_set_binds_deciders_targets_and_gates_to_their_flags() {
    let (server, space) = knowledge_context().await;
    let mut member = vec!["member", "add", SECOND_USERNAME, "--role", "contributor"];
    member.extend(["--space", &space]);
    assert_success(&server.run(&member).await);
    let output = set(
        &server,
        &space,
        &[
            "--target",
            "Load time at most 120 ms from 180 ms",
            "--check",
            "Reads right",
            "--decided-by",
            &SECOND_USERNAME.to_uppercase(),
            "--evidence",
            "A review",
            "--gate",
            "Refunds over $500",
            "--person",
            SECOND_USERNAME,
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    let checks = &goal["checks"];
    assert_eq!(checks[0]["kind"], "target");
    assert_eq!(checks[1]["kind"], "judgment");
    assert_eq!(checks[0]["target"]["baseline"], 180.0);
    assert_eq!(checks[0]["target"]["unit"], "ms");
    assert_eq!(checks[1]["decider"]["name"], SECOND_USERNAME);
    assert_eq!(goal["terms"]["gates"][0]["person"]["name"], SECOND_USERNAME);
    let evidence = &checks[1]["evidence_needed"]["parts"][0]["quoted"];
    assert_eq!(evidence, "A review");
    let mismatch = set(
        &server,
        &space,
        &["--target", "Load time at most 120 ms from 180 s", "--json"],
    )
    .await;
    assert_json_error(&mismatch, 1, "goal.unit_mismatch");
    assert!(
        String::from_utf8_lossy(&mismatch.stderr)
            .contains("Not recorded: the baseline of C-1 is in s, not ms.")
    );
    let unknown = set(
        &server,
        &space,
        &[
            "--check",
            "Reads right",
            "--decided-by",
            "Nobody here",
            "--json",
        ],
    )
    .await;
    assert_json_error(&unknown, 2, "cli.usage");
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("Nobody here"));
}

#[tokio::test]
async fn goal_flags_refuse_what_they_cannot_read() {
    let (server, space) = knowledge_context().await;
    for flags in [
        vec!["--check", "Ready", "--budget", "400"],
        vec!["--target", "load 120 ms"],
        vec!["--target", "Load time at most 120 ms"],
        vec!["--decided-by", "someone", "--check", "Ready"],
    ] {
        let mut flags = flags;
        flags.push("--json");
        assert_json_error(&set(&server, &space, &flags).await, 2, "cli.usage");
    }
    assert_set_refusals(&server, &space).await;
    let address = format!("{}/team/{space}/goals/G-1", server.url);
    assert_json_error(
        &server
            .run(&[
                "goal",
                "show",
                &format!("{address}?v=2"),
                "--version",
                "1",
                "--json",
            ])
            .await,
        2,
        "cli.usage",
    );
    for command in [vec!["goal", "show"], vec!["open"]] {
        let unknown = format!("{address}/anything");
        let mut args = command;
        args.extend([&unknown, "--json"]);
        assert_json_error(&server.run(&args).await, 4, "not_found.generic");
    }
    assert_json_error(
        &server
            .run(&["open", &format!("{address}/history"), "--json"])
            .await,
        7,
        "server.feature_unsupported",
    );
    let made = set(&server, &space, &["--check", "Ready", "--json"]).await;
    assert_success(&made);
    let other = create(&server, "Other").await;
    assert_json_error(
        &server
            .run(&[
                "goal",
                "show",
                body(&made)["id"].as_str().unwrap_or_default(),
                "--space",
                &other,
                "--json",
            ])
            .await,
        4,
        "not_found.generic",
    );
}

async fn set(server: &Server, space: &str, flags: &[&str]) -> Output {
    let mut args = vec![
        "goal",
        "set",
        "--space",
        space,
        "--outcome",
        "Launch the partner program",
        "--due",
        "2099-12-05",
    ];
    args.extend_from_slice(flags);
    server.run(&args).await
}

async fn assert_set_refusals(server: &Server, space: &str) {
    assert_json_error(
        &server
            .run(&[
                "goal",
                "set",
                "--space",
                space,
                "--outcome",
                "Launch",
                "--check",
                "Ready",
                "--due",
                "2026-13-01",
                "--json",
            ])
            .await,
        2,
        "cli.usage",
    );
    assert_json_error(
        &set(
            server,
            space,
            &[
                "--target",
                "Load time at most 120 ms from 180 ms",
                "--decided-by",
                &server.username,
                "--json",
            ],
        )
        .await,
        2,
        "validation.failed",
    );
    let address = format!("{}/team/{space}/goals/G-1?v=0", server.url);
    let invalid = server.run(&["goal", "show", &address, "--json"]).await;
    assert_json_error(&invalid, 2, "cli.usage");
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Choose one positive version."));
}

#[tokio::test]
async fn goal_change_refuses_conflicting_decider_kind() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let path = format!("{}/goals/G-1", space_path(&space));
    let original = get(&server, &path).await;
    for flags in [
        vec!["--kind", "pass_fail", "--decided-by", &server.username],
        vec!["--decided-by", &server.username, "--kind", "pass_fail"],
    ] {
        let mut args = vec!["--edit-check", "C-1"];
        args.extend(flags);
        args.push("--json");
        let refused = goal_command(&server, &space, "change", &args).await;
        assert_json_error(&refused, 2, "cli.usage");
        assert_eq!(get(&server, &path).await, original);
    }
}

#[tokio::test]
async fn goal_change_refuses_conflicting_target_kind() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let path = format!("{}/goals/G-1", space_path(&space));
    let original = get(&server, &path).await;
    for flags in [
        vec![
            "--kind",
            "pass_fail",
            "--target",
            "Load at most 120 ms from 180 ms",
        ],
        vec![
            "--target",
            "Load at most 120 ms from 180 ms",
            "--kind",
            "pass_fail",
        ],
    ] {
        let mut args = vec!["--edit-check", "C-1"];
        args.extend(flags);
        args.push("--json");
        let refused = goal_command(&server, &space, "change", &args).await;
        assert_json_error(&refused, 2, "cli.usage");
        assert_eq!(get(&server, &path).await, original);
    }
}

#[tokio::test]
async fn goal_gate_refuses_duplicate_wording() {
    let (server, space) = knowledge_context().await;
    assert_success(
        &set(
            &server,
            &space,
            &[
                "--check",
                "Ready",
                "--gate",
                "Original",
                "--person",
                &server.username,
            ],
        )
        .await,
    );
    let path = format!("{}/goals/G-1", space_path(&space));
    let original = get(&server, &path).await;
    let refused = goal_command(
        &server,
        &space,
        "gate",
        &["--edit", "1", "--wording", "A", "--wording", "B", "--json"],
    )
    .await;
    assert_json_error(&refused, 2, "cli.usage");
    assert_eq!(get(&server, &path).await, original);
}

#[tokio::test]
async fn goal_gate_refuses_wording_after_add() {
    let (server, space) = knowledge_context().await;
    assert_success(
        &set(
            &server,
            &space,
            &[
                "--check",
                "Ready",
                "--gate",
                "Original",
                "--person",
                &server.username,
            ],
        )
        .await,
    );
    let path = format!("{}/goals/G-1", space_path(&space));
    let original = get(&server, &path).await;
    let refused = goal_command(
        &server,
        &space,
        "gate",
        &[
            "--edit",
            "1",
            "--person",
            &server.username,
            "--add",
            "Refunds",
            "--wording",
            "Oops",
            "--person",
            &server.username,
            "--json",
        ],
    )
    .await;
    assert_json_error(&refused, 2, "cli.usage");
    assert_eq!(get(&server, &path).await, original);
}

#[tokio::test]
async fn goal_change_gate_drop_and_reopen_from_the_terminal() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--role",
                "contributor",
                "--space",
                &space,
            ])
            .await,
    );
    let changed = goal_command(&server, &space, "change", &["--due", "2099-12-06"]).await;
    assert_success(&changed);
    assert!(
        String::from_utf8_lossy(&changed.stdout)
            .contains(&format!("Terms v2 · changed by {}", server.username))
    );
    assert_goal_current(&server, &space, 2, "active").await;
    assert_json_error(
        &goal_command(
            &server,
            &space,
            "change",
            &["--version", "1", "--due", "2099-12-07", "--json"],
        )
        .await,
        1,
        "goal.version_changed",
    );
    let gate = goal_command(
        &server,
        &space,
        "gate",
        &["--add", "Partner refunds", "--person", SECOND_USERNAME],
    )
    .await;
    assert_success(&gate);
    assert!(String::from_utf8_lossy(&gate.stdout).contains("1. Partner refunds · asks user-two"));
    assert_goal_current(&server, &space, 3, "active").await;
    assert_success(&goal_command(&server, &space, "gate", &["--remove", "1"]).await);
    assert_goal_current(&server, &space, 4, "active").await;
    assert_drop_confirmation(&server, &space).await;
    let dropped = goal_command(
        &server,
        &space,
        "drop",
        &["--reason", "Partner pulled out", "--yes"],
    )
    .await;
    assert_success(&dropped);
    assert!(String::from_utf8_lossy(&dropped.stdout).contains("Dropped: 'Partner pulled out'"));
    assert_goal_current(&server, &space, 4, "dropped").await;
    let reopened = goal_command(&server, &space, "reopen", &[]).await;
    assert_success(&reopened);
    assert!(String::from_utf8_lossy(&reopened.stdout).contains(" · Active · "));
    assert_goal_current(&server, &space, 5, "active").await;
}

#[tokio::test]
async fn goal_confirm_and_not_yet_from_the_terminal() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let first = pass_and_read_request(&server, &space).await;
    let refused = goal_command(&server, &space, "confirm", &[]).await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stdout).contains("C-1 · Ready · "));
    assert_eq!(pass_and_read_request(&server, &space).await, first);
    let answered = goal_command(&server, &space, "not-yet", &["--reason", "No EU page"]).await;
    assert_success(&answered);
    assert!(String::from_utf8_lossy(&answered.stdout).contains("said not yet: 'No EU page'"));
    let second = pass_and_read_request(&server, &space).await;
    let args = [
        "request",
        "not-yet",
        &second,
        "--reason",
        "Still none",
        "--space",
        &space,
    ];
    let answered = server.run(&args).await;
    assert_success(&answered);
    assert!(String::from_utf8_lossy(&answered.stdout).contains("said not yet: 'Still none'"));
    let third = pass_and_read_request(&server, &space).await;
    let args = ["request", "confirm", &third, "--yes", "--space", &space];
    let confirmed = server.run(&args).await;
    assert_success(&confirmed);
    assert!(String::from_utf8_lossy(&confirmed.stdout).contains(" · Achieved · "));
    assert_success(&goal_command(&server, &space, "reopen", &[]).await);
    pass_and_read_request(&server, &space).await;
    let confirmed = goal_command(&server, &space, "confirm", &["--yes"]).await;
    assert_success(&confirmed);
    assert!(String::from_utf8_lossy(&confirmed.stdout).contains("confirmed by "));
}

/// Passes C-1 when the goal isn't waiting yet, and gives the open request's key.
async fn pass_and_read_request(server: &Server, space: &str) -> String {
    let path = format!("{}/goals/G-1", space_path(space));
    if get(server, &path).await["waiting"][0].is_null() {
        let flags = [
            "C-1",
            "--pass",
            "--evidence",
            "https://ci.example.com/runs/1",
        ];
        let goal = get(server, &path).await;
        let wording = goal["terms"]["checks"][0]["wording_version"].to_string();
        let mut flags = flags.to_vec();
        flags.extend_from_slice(&["--wording-version", &wording]);
        assert_success(&goal_command(server, space, "check", &flags).await);
    }
    let goal = get(server, &path).await;
    goal["waiting"][0]["request"]["key"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

async fn goal_command(server: &Server, space: &str, verb: &str, flags: &[&str]) -> Output {
    let mut args = vec!["goal", verb, "G-1", "--space", space];
    args.extend_from_slice(flags);
    server.run(&args).await
}

async fn assert_goal_current(server: &Server, space: &str, version: i64, state: &str) {
    let goal = get(server, &format!("{}/goals/G-1", space_path(space))).await;
    assert_eq!(goal["terms"]["version"], version);
    assert_eq!(goal["state"], state);
    let shown = goal_command(server, space, "show", &["--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown), goal);
}

async fn assert_drop_confirmation(server: &Server, space: &str) {
    for json in [false, true] {
        let mut flags = vec!["--reason", "Partner pulled out"];
        if json {
            flags.push("--json");
        }
        let refused = goal_command(server, space, "drop", &flags).await;
        assert_eq!(refused.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&refused.stderr)
                .contains("This needs confirming. Run it again with --yes.")
        );
        if json {
            let problem = assert_json_error(&refused, 2, "cli.cancelled");
            assert_eq!(problem["preview"], json!([]));
        }
        assert_goal_current(server, space, 4, "active").await;
    }
}

#[tokio::test]
async fn goal_writes_refuse_a_person_who_is_not_the_owner() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--role",
                "contributor",
                "--space",
                &space,
            ])
            .await,
    );
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let refused = server
        .run_as(
            SECOND_USERNAME,
            &[
                "goal",
                "change",
                "G-1",
                "--space",
                &space,
                "--due",
                "2099-12-06",
                "--json",
            ],
        )
        .await;
    assert_json_error(&refused, 1, "access.role_not_allowed");
    assert!(String::from_utf8_lossy(&refused.stderr).contains(&format!(
        "G-1 is not changed. Only {} can edit G-1.",
        server.username
    )));
    assert_goal_current(&server, &space, 1, "active").await;
}

#[tokio::test]
async fn goal_release_takes_an_agent_off_from_the_terminal() {
    let (server, space, agent) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let path = format!("{}/goals/G-1", space_path(&space));
    let token = agent["access_token"].as_str();
    server
        .json(Method::POST, &format!("{path}/pursue"), json!(null), token)
        .await;
    let pursued = get(&server, &path).await;
    let pursuer = pursued["pursuer"]["words"].as_str().unwrap();
    let shown = goal_command(&server, &space, "show", &[]).await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains(pursuer));
    let released = goal_command(&server, &space, "release", &["--reason", "Wrong goal"]).await;
    assert_success(&released);
    let goal = get(&server, &path).await;
    let words = goal["released"]["words"].as_str().unwrap();
    assert!(words.ends_with("'Wrong goal'"), "{words}");
    for output in [released, goal_command(&server, &space, "show", &[]).await] {
        assert!(String::from_utf8_lossy(&output.stdout).contains(words));
    }
    let flags = ["--reason", "Wrong goal", "--json"];
    let again = goal_command(&server, &space, "release", &flags).await;
    assert_json_error(&again, 1, "goal.not_pursuer");
    server
        .json(Method::POST, &format!("{path}/join"), json!(null), token)
        .await;
    let shown = goal_command(&server, &space, "show", &[]).await;
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains(" · verifying G-1 since "), "{text}");
    assert!(
        !text.contains(&format!(" for {} · verifying G-1 since ", server.username)),
        "{text}"
    );
}

#[tokio::test]
async fn goal_check_records_findings_from_the_terminal() {
    let (server, space) = knowledge_context().await;
    let member = ["member", "add", SECOND_USERNAME, "--role", "contributor"];
    assert_success(
        &server
            .run(&[&member[..], &["--space", &space]].concat())
            .await,
    );
    let target = ["--target", "Load time at most 120 ms from 180 ms"];
    let judgment = ["--check", "Reads right", "--decided-by", SECOND_USERNAME];
    let checks = [&target[..], &judgment[..], &["--check", "Legal agrees"]].concat();
    assert_success(&set(&server, &space, &checks).await);
    let me = &server.username;
    for (check, flags, start) in [
        ("C-3", vec!["--pass"], format!("C-3 · {me} checked this · ")),
        (
            "C-3",
            vec!["--fail"],
            format!("C-3 · failure reported by {me}"),
        ),
        (
            "C-1",
            vec!["--reading", "117 ms"],
            format!("C-1 · 117 ms · at most 120 ms · {me} checked this · "),
        ),
        (
            "C-2",
            vec!["--fail"],
            format!("C-2 · {me} says it isn't ready · {SECOND_USERNAME} decides"),
        ),
    ] {
        let output = check_goal(&server, &space, check, &flags).await;
        assert_success(&output);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.starts_with(&start), "{text}");
    }
    for (check, flags, exit, code) in [
        ("C-1", vec!["--reading", "2 s"], 1, "goal.unit_mismatch"),
        (
            "C-3",
            vec!["--reading", "117 ms"],
            1,
            "goal.not_target_check",
        ),
        ("C-1", vec!["--pass"], 2, "validation.failed"),
    ] {
        let flags = [flags, vec!["--json"]].concat();
        assert_json_error(
            &check_goal(&server, &space, check, &flags).await,
            exit,
            code,
        );
    }
}

async fn check_goal(server: &Server, space: &str, check: &str, flags: &[&str]) -> Output {
    let mut args = vec!["goal", "check", "G-1", check, "--space", space];
    args.extend_from_slice(flags);
    args.extend(["--note", "Tried it", "--wording-version", "1"]);
    server.run(&args).await
}

#[tokio::test]
async fn goal_change_says_which_results_it_cleared() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    let checks = ["--check", "Ready", "--check", "Legal agrees"];
    assert_success(&set(&server, &space, &checks).await);
    assert_success(&check_goal(&server, &space, "C-1", &["--pass"]).await);
    assert_success(&check_goal(&server, &space, "C-2", &["--fail"]).await);
    let first = ["--edit-check", "C-1", "--wording", "Ready to ship"];
    let second = ["--edit-check", "C-2", "--wording", "Legal signed"];

    let changed = goal_command(&server, &space, "change", &[first, second].concat()).await;

    assert_success(&changed);
    let text = String::from_utf8_lossy(&changed.stdout);
    assert!(text.contains("C-1 changed, so its pass cleared."), "{text}");
    assert!(
        text.contains("C-2 changed, so its failure cleared."),
        "{text}"
    );
}

#[tokio::test]
async fn goal_show_prints_wording_version_of_each_check() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);

    let shown = goal_command(&server, &space, "show", &[]).await;

    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains(" · wording version 1\n"), "{text}");
}

#[tokio::test]
async fn open_goal_version_names_later_version() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    assert_success(&goal_command(&server, &space, "change", &["--due", "2099-12-06"]).await);
    let address = format!("{}/team/{space}/goals/G-1?v=1", server.url);
    let old = get(&server, &format!("{}/goals/G-1?v=1", space_path(&space))).await;
    let human = server.run(&["open", &address]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Terms v1"));
    assert!(text.contains("A later version exists: version 2."));
    let opened = server.run(&["open", &address, "--json"]).await;
    assert_success(&opened);
    let mut expected = old.clone();
    expected["notice"] = json!("A later version exists: version 2.");
    expected["latest_version"] = json!(2);
    assert_eq!(body(&opened), expected);
    let shown = server.run(&["goal", "show", &address, "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown), old);
}

#[tokio::test]
async fn goal_show_prints_its_work() {
    let (server, space, agent) = task_context().await;
    let created = set(
        &server,
        &space,
        &["--title", "Launch plan", "--check", "Ready", "--json"],
    )
    .await;
    assert_success(&created);
    let person_id = body(&created)["owner"]["id"].as_str().unwrap().to_owned();
    seed_goal_work_mix(&server, &space, &agent, &person_id).await;
    let shown = server
        .run(&["goal", "show", "G-1", "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("Work · 1 waiting · 1 done\n"));
    assert!(text.contains("R-1 · Which host?\n"));
    assert!(text.contains("T-2 · Done task · "));
    let shown_json = server
        .run(&["goal", "show", "G-1", "--space", &space, "--json"])
        .await;
    assert_success(&shown_json);
    let web = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(body(&shown_json)["work"], web["work"]);
}

async fn seed_goal_work_mix(server: &Server, space: &str, agent: &Value, person_id: &str) {
    let token = agent["access_token"].as_str();
    let waiting = post_task(
        server,
        space,
        token,
        json!({"title":"Waiting task", "goal":"G-1"}),
    )
    .await;
    let ask = json!({"to": person_id, "task_id": waiting["task_id"], "question": "Which host?", "wait": true});
    server
        .json(
            Method::POST,
            &format!("{}/requests/ask", space_path(space)),
            ask,
            token,
        )
        .await;
    let done = post_task(
        server,
        space,
        token,
        json!({"title":"Done task", "goal":"G-1"}),
    )
    .await;
    let done_id = done["task_id"].as_str().unwrap_or_default();
    server
        .json(
            Method::POST,
            &format!("{}/tasks/{done_id}/finish", space_path(space)),
            json!({"state":"done", "result":{"headline":"Shipped"}}),
            token,
        )
        .await;
}

async fn post_task(server: &Server, space: &str, token: Option<&str>, body: Value) -> Value {
    server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(space)),
            body,
            token,
        )
        .await
}

#[tokio::test]
async fn goal_round_records_from_the_terminal_and_prints_doing_now() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let choice = (Some(agent_id.as_str()), Some(space.as_str()));
    let env = agent_shell(&server, Some(&tokens), choice, "r1").await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);

    let file = server.directory.path().join("round.json");
    let payload = json!({
        "decisions": [{"choice": "Ship launch email"}],
        "found": [{"words": "Staging passed"}],
        "findings": [{"check": "C-1", "verdict": "pass", "evidence": "https://ci.example.com/1"}]
    });
    fs::write(&file, payload.to_string()).unwrap();
    let args = [
        "goal",
        "round",
        "G-1",
        "--headline",
        "Drafting launch email",
    ];
    let file_flag = ["--body-file", file.to_str().unwrap()];
    let r1 = run_shell(&server, &env, &[&args[..], &file_flag[..]].concat()).await;
    assert_success(&r1);
    let out1 = String::from_utf8_lossy(&r1.stdout);
    assert!(out1.contains("Round 1"), "{out1}");
    assert!(out1.contains("Harbor says C-1 passes"), "{out1}");

    let r2_args = [
        "goal",
        "round",
        "G-1",
        "--headline",
        "Second pass",
        "--json",
    ];
    let r2 = run_shell(&server, &env, &r2_args).await;
    assert_success(&r2);
    assert_eq!(body(&r2)["number"], 2);
    assert_cli_doing_now(&server, &space).await;
}

async fn assert_cli_doing_now(server: &Server, space: &str) {
    let shown = server.run(&["goal", "show", "G-1", "--space", space]).await;
    assert_success(&shown);
    let shown_text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown_text.contains("Doing now: Second pass (just now)"),
        "{shown_text}"
    );
    let web_goal = get(server, &format!("{}/goals/G-1", space_path(space))).await;
    let shown_json = server
        .run(&["goal", "show", "G-1", "--space", space, "--json"])
        .await;
    assert_success(&shown_json);
    assert_eq!(body(&shown_json)["doing_now"], web_goal["doing_now"]);
}

#[tokio::test]
async fn goal_plan_and_pursue_from_the_terminal() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    let quill_tok = server.agent("Quill").await;
    let quill_id = find_agent_id(&server, "Quill").await;
    let env_q = agent_shell(
        &server,
        Some(&quill_tok),
        (Some(quill_id.as_str()), Some(space.as_str())),
        "p1",
    )
    .await;
    assert_success(&run_shell(&server, &env_q, &["goal", "pursue", "G-1"]).await);
    let file = server.directory.path().join("plan.json");
    let payload = json!({
        "base": 0,
        "items": [{"title": "Draft", "brief": "Draft copy.", "verifies": ["C-1"]}]
    });
    assert!(fs::write(&file, payload.to_string()).is_ok());
    let file_path = file.to_string_lossy();
    let planned = run_shell(
        &server,
        &env_q,
        &[
            "goal",
            "plan",
            "G-1",
            "--reason",
            "Initial CLI plan",
            "--body-file",
            file_path.as_ref(),
        ],
    )
    .await;
    assert_success(&planned);
    let out = String::from_utf8_lossy(&planned.stdout);
    assert!(
        out.contains("Plan rev 1 recorded · no round cap stated."),
        "{out}"
    );
    assert!(out.contains("Plan rev 1 · 0 of 1 items done"), "{out}");
    assert_cli_handover(&server, &space, &env_q).await;
}

async fn assert_cli_handover(server: &Server, space: &str, env_q: &[(String, String)]) {
    assert_success(
        &run_shell(
            server,
            env_q,
            &["goal", "release", "G-1", "--reason", "Hand off"],
        )
        .await,
    );
    let ledger_tok = server.agent("Ledger").await;
    let ledger_id = find_agent_id(server, "Ledger").await;
    let env_l = agent_shell(
        server,
        Some(&ledger_tok),
        (Some(ledger_id.as_str()), Some(space)),
        "p2",
    )
    .await;
    let pursued = run_shell(server, &env_l, &["goal", "pursue", "G-1"]).await;
    assert_success(&pursued);
    let out = String::from_utf8_lossy(&pursued.stdout);
    assert!(out.contains("Plan rev 1 · 0 of 1 items done"), "{out}");
    assert!(
        out.contains(
            "You took over G-1 from Quill. Read back its plan in one line in your next round."
        ),
        "{out}"
    );
    let round_file = server.directory.path().join("round-readback.json");
    assert!(
        fs::write(
            &round_file,
            json!({"plan_read_back": "Continuing G-1 draft."}).to_string(),
        )
        .is_ok()
    );
    let round_path = round_file.to_string_lossy();
    assert_success(
        &run_shell(
            server,
            &env_l,
            &[
                "goal",
                "round",
                "G-1",
                "--headline",
                "Read back",
                "--body-file",
                round_path.as_ref(),
            ],
        )
        .await,
    );
}

#[tokio::test]
async fn agent_shell_relays_goal_confirmation() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--role",
        "contributor",
        "--space",
        &space,
    ];
    assert_success(&server.run(&add).await);
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let pass_args = [
        "goal",
        "check",
        "G-1",
        "C-1",
        "--pass",
        "--evidence",
        "https://ci.example.com/1",
        "--wording-version",
        "1",
        "--space",
        &space,
    ];
    assert_success(&server.run_as(SECOND_USERNAME, &pass_args).await);
    let tokens = server.agent("Juno").await;
    let agent_id = find_agent_id(&server, "Juno").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "relay",
    )
    .await;
    assert_shell_goal_relays(&server, &space, &env, &pass_args).await;
}

async fn assert_shell_goal_relays(
    server: &Server,
    space: &str,
    env: &[(String, String)],
    pass_args: &[&str],
) {
    let missing = run_shell(
        server,
        env,
        &["goal", "not-yet", "G-1", "--reason", "Wait", "--json"],
    )
    .await;
    assert_json_error(&missing, 2, "validation.failed");
    let not_yet = run_shell(
        server,
        env,
        &[
            "goal",
            "not-yet",
            "G-1",
            "--reason",
            "Need docs",
            "--quote",
            "Need docs",
        ],
    )
    .await;
    assert_success(&not_yet);
    assert!(String::from_utf8_lossy(&not_yet.stdout).contains("said not yet: 'Need docs'"));
    assert_success(&server.run_as(SECOND_USERNAME, pass_args).await);
    let person_quote = goal_command(
        server,
        space,
        "not-yet",
        &["--reason", "No", "--quote", "Nope", "--json"],
    )
    .await;
    assert_json_error(&person_quote, 2, "validation.failed");
    let preview_quote =
        goal_command(server, space, "confirm", &["--quote", "Nope", "--json"]).await;
    let preview_err = assert_json_error(&preview_quote, 2, "validation.failed");
    assert_eq!(preview_err["errors"][0]["field"], "quote");
    let req_key = get(server, &format!("{}/goals/G-1", space_path(space))).await["waiting"][0]
        ["request"]["key"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let confirmed = run_shell(
        server,
        env,
        &[
            "request", "confirm", &req_key, "--yes", "--quote", "Ship G-1",
        ],
    )
    .await;
    assert_success(&confirmed);
    assert!(String::from_utf8_lossy(&confirmed.stdout).contains(" · Achieved · "));
}

#[tokio::test]
async fn goal_list_pursuer_accepts_reader_form_and_refuses_ambiguous_name() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let member = ["member", "add", SECOND_USERNAME, "--space", &space];
    assert_success(
        &server
            .run(&[&member[..], &["--role", "contributor"]].concat())
            .await,
    );
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    assert_success(&set(&server, &space, &["--check", "Done"]).await);
    let mine = server.agent("Harbor").await;
    let theirs = server.agent_as("Harbor", SECOND_USERNAME).await;
    let mine_id = find_agent_id(&server, "Harbor").await;
    for (goal, agent) in [("G-1", &mine), ("G-2", &theirs)] {
        let path = format!("{}/goals/{goal}/pursue", space_path(&space));
        server
            .json(
                Method::POST,
                &path,
                json!(null),
                agent["access_token"].as_str(),
            )
            .await;
    }
    assert_pursuer_filters(&server, &space, &mine_id).await;
}

async fn assert_pursuer_filters(server: &Server, space: &str, mine_id: &str) {
    let sponsor = &server.username;
    for flag in [format!("{sponsor}'s Harbor"), mine_id.to_owned()] {
        let out = server
            .run_as(
                SECOND_USERNAME,
                &[
                    "goal",
                    "list",
                    "--space",
                    space,
                    "--pursuer",
                    &flag,
                    "--json",
                ],
            )
            .await;
        assert_success(&out);
        let items = list_items(&out);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["key"], "G-1");
    }
    let ambiguous = server
        .run_as(
            SECOND_USERNAME,
            &[
                "goal",
                "list",
                "--space",
                space,
                "--pursuer",
                "Harbor",
                "--json",
            ],
        )
        .await;
    assert_eq!(ambiguous.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(
        stderr.contains(&format!("{sponsor}'s Harbor ({mine_id})")),
        "{stderr}"
    );
    assert!(stderr.contains("Harbor ("), "{stderr}");
}

#[tokio::test]
async fn goal_show_qualifies_another_persons_verifier_agent() {
    let server = team().await;
    let space = create(&server, "Team").await;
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
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let harbor = server.agent("Harbor").await;
    server
        .json(
            Method::POST,
            &format!("{}/goals/G-1/join", space_path(&space)),
            json!(null),
            harbor["access_token"].as_str(),
        )
        .await;
    let sponsor = &server.username;
    let owner = server
        .run(&["goal", "show", "G-1", "--space", &space])
        .await;
    assert_success(&owner);
    let owner_text = String::from_utf8_lossy(&owner.stdout);
    assert!(
        owner_text.contains("Harbor (Harbor) · verifying G-1 since "),
        "{owner_text}"
    );
    assert!(
        !owner_text.contains(&format!("{sponsor}'s Harbor")),
        "{owner_text}"
    );
    let other = server
        .run_as(SECOND_USERNAME, &["goal", "show", "G-1", "--space", &space])
        .await;
    assert_success(&other);
    let other_text = String::from_utf8_lossy(&other.stdout);
    assert!(
        other_text.contains(&format!(
            "{sponsor}'s Harbor (Harbor) · verifying G-1 since "
        )),
        "{other_text}"
    );
}

#[tokio::test]
async fn goal_list_pursuer_ignores_declined_agent_with_same_name() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let member = ["member", "add", SECOND_USERNAME, "--space", &space];
    assert_success(
        &server
            .run(&[&member[..], &["--role", "contributor"]].concat())
            .await,
    );
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let mine = server.agent("Harbor").await;
    let pursue = format!("{}/goals/G-1/pursue", space_path(&space));
    server
        .json(
            Method::POST,
            &pursue,
            json!(null),
            mine["access_token"].as_str(),
        )
        .await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    server.agent_as("Harbor", SECOND_USERNAME).await;
    let requests = server
        .run(&["request", "list", "--space", &space, "--json"])
        .await;
    assert_success(&requests);
    let declined_id = list_items(&requests)
        .into_iter()
        .find(|row| row["kind"] == "approval" && row["agent_join"].is_object())
        .unwrap()["requester_agent_id"]
        .as_str()
        .unwrap()
        .to_owned();
    server
        .web_decide_agent(&declined_id, &space, "decline")
        .await;
    let out = server
        .run_as(
            SECOND_USERNAME,
            &[
                "goal",
                "list",
                "--space",
                &space,
                "--pursuer",
                "Harbor",
                "--json",
            ],
        )
        .await;
    assert_success(&out);
    let items = list_items(&out);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["key"], "G-1");
    assert_declined_pursuer_excluded(&server, &space).await;
}

async fn assert_declined_pursuer_excluded(server: &Server, space: &str) {
    let owner = server
        .run(&[
            "goal",
            "list",
            "--space",
            space,
            "--pursuer",
            "Harbor",
            "--json",
        ])
        .await;
    assert_success(&owner);
    let items = list_items(&owner);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["key"], "G-1");
    let empty = server
        .run(&[
            "goal",
            "list",
            "--space",
            space,
            "--pursuer",
            &format!("{SECOND_USERNAME}'s Harbor"),
            "--json",
        ])
        .await;
    assert_success(&empty);
    assert!(list_items(&empty).is_empty());
}

#[tokio::test]
async fn goal_proposal_waits_for_request_approval_before_pursuit() {
    let server = Server::signed_in().await;
    let space = create(&server, "Proposals").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "proposal",
    )
    .await;
    let result = run_shell(
        &server,
        &env,
        &[
            "goal",
            "propose",
            "--space",
            &space,
            "--outcome",
            "Ship the release",
            "--check",
            "The export opens",
            "--inferred",
            "check:1",
            "--due",
            "2099-12-31",
            "--json",
        ],
    )
    .await;
    assert_success(&result);
    let goal = body(&result);
    assert_eq!(goal["state"], "proposed");
    let shown = run_shell(&server, &env, &["goal", "show", "G-1"]).await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("inferred"));
    assert_json_error(
        &run_shell(&server, &env, &["goal", "pursue", "G-1", "--json"]).await,
        1,
        "goal.state_invalid",
    );
    let key = goal["proposed"]["request"]["key"].as_str().unwrap();
    assert_success(
        &server
            .run(&["request", "approve", key, "--space", &space])
            .await,
    );
    assert_proposal_decision_repeats(&server, (&space, key)).await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
}

#[tokio::test]
async fn goal_proposal_can_be_approved_after_space_restore() {
    let server = Server::signed_in().await;
    let space = create(&server, "Release plan").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "restored-proposal",
    )
    .await;
    let proposal = run_shell(
        &server,
        &env,
        &[
            "goal",
            "propose",
            "--space",
            &space,
            "--outcome",
            "Ship the release",
            "--check",
            "The export opens",
            "--due",
            "2099-12-31",
            "--json",
        ],
    )
    .await;
    assert_success(&proposal);
    assert_success(&server.run(&["space", "archive", &space, "--yes"]).await);
    assert_success(&server.run(&["space", "restore", &space]).await);
    let approved = server
        .run(&["goal", "approve", "G-1", "--space", &space, "--json"])
        .await;
    assert_success(&approved);
    assert_eq!(body(&approved)["state"], "active");
    let read = server
        .run(&["request", "show", "R-2", "--space", &space, "--json"])
        .await;
    assert_success(&read);
    assert_eq!(body(&read)["requester_agent_name"], "Harbor");
}

#[tokio::test]
async fn goal_proposal_can_be_declined_and_repeated_through_requests() {
    let server = Server::signed_in().await;
    let space = create(&server, "Decline proposal").await;
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "decline-proposal",
    )
    .await;
    let result = run_shell(
        &server,
        &env,
        &[
            "goal",
            "propose",
            "--space",
            &space,
            "--outcome",
            "Ship the release",
            "--check",
            "The export opens",
            "--due",
            "2099-12-31",
            "--json",
        ],
    )
    .await;
    assert_success(&result);
    let goal = body(&result);
    let key = goal["proposed"]["request"]["key"].as_str().unwrap();
    let missing = server
        .run(&["request", "decline", key, "--space", &space, "--json"])
        .await;
    assert_json_error(&missing, 2, "cli.usage");
    assert!(String::from_utf8_lossy(&missing.stderr).contains("reason"));
    let args = [
        "request", "decline", key, "--space", &space, "--text", "Later", "--json",
    ];
    assert_success(&server.run(&args).await);
    assert_success(&server.run(&args).await);
    assert_json_error(
        &server
            .run(&["request", "approve", key, "--space", &space, "--json"])
            .await,
        1,
        "request.already_decided",
    );
}

async fn assert_proposal_decision_repeats(server: &Server, (space, key): (&str, &str)) {
    assert_success(
        &server
            .run(&["request", "approve", key, "--space", space])
            .await,
    );
    assert_json_error(
        &server
            .run(&[
                "request", "decline", key, "--space", space, "--text", "Later", "--json",
            ])
            .await,
        1,
        "request.already_decided",
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires its goal records, responses and terminal handles."
)]
async fn claimed_confirmation() -> (Server, String, Value) {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let agent = server.agent("Quill").await;
    let path = format!("{}/goals/G-1", space_path(&space));
    server
        .json(
            Method::POST,
            &format!("{path}/pursue"),
            json!(null),
            agent["access_token"].as_str(),
        )
        .await;
    server
        .json(
            Method::POST,
            &format!("{path}/checks/C-1/findings"),
            json!({"verdict":"pass","evidence":"https://ci.example.com/runs/1"}),
            agent["access_token"].as_str(),
        )
        .await;
    let goal = get(&server, &path).await;
    let req = get(
        &server,
        &format!(
            "{}/requests/{}",
            space_path(&space),
            goal["waiting"][0]["request"]["id"].as_str().unwrap()
        ),
    )
    .await;
    (server, space, req)
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires its goal records, responses and terminal handles."
)]
async fn goal_page_decision(server: &Server, space: &str, request: &Value, not_yet: bool) {
    let session = server.web_session(&server.username).await;
    let path = format!("{}/goals/G-1", space_path(space));
    let input = if not_yet {
        json!({"request":request["id"],"reason":"The EU page isn't live"})
    } else {
        server
            .internal_json(
                Method::POST,
                "/v1/namespaces/team/step-ups",
                json!({"request":request["id"],"decision":"confirm","password":PASSWORD}),
                Some(&session),
            )
            .await;
        let goal = get(server, &path).await;
        json!({"request":request["id"],"revision":goal["revision"],"passes":["C-1"],"confirm":true})
    };
    let response = server
        .client
        .post(format!(
            "{}{path}/{}",
            server.internal_url,
            if not_yet { "not-yet" } else { "confirm" }
        ))
        .bearer_auth(&session)
        .header("Lorebay-Channel", "step-up")
        .json(&input)
        .send()
        .await
        .unwrap();
    assert!(
        response.status().is_success(),
        "{}",
        response.text().await.unwrap()
    );
}

#[tokio::test]
async fn goal_confirm_no_wait_exits_five() {
    let (server, space, request) = claimed_confirmation().await;
    let shown = server
        .run(&[
            "request",
            "show",
            request["key"].as_str().unwrap(),
            "--space",
            &space,
        ])
        .await;
    assert!(
        String::from_utf8_lossy(&shown.stdout).contains("Confirm (requires step-up · ordinary)")
    );
    let (opener, marker) = server.browser_opener();
    for (command, key) in [
        ("goal", "G-1"),
        ("request", request["key"].as_str().unwrap()),
    ] {
        let output = server
            .cli(&[command, "confirm", key, "--space", &space, "--no-wait"])
            .env("BROWSER", &opener)
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(5));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(request["short_link"].as_str().unwrap())
        );
        assert!(!marker.exists());
    }
}

#[cfg_attr(target_os = "macos", ignore = "webbrowser ignores BROWSER on macOS")]
#[tokio::test]
async fn goal_confirm_prints_what_was_decided_on_the_step_up_page() {
    for not_yet in [false, true] {
        let (server, space, request) = claimed_confirmation().await;
        let (opener, marker) = server.browser_opener();
        let child = server
            .cli(&["goal", "confirm", "G-1", "--space", &space])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        assert_eq!(
            server.wait_for_browser_url(&marker).await,
            request["short_link"].as_str().unwrap()
        );
        goal_page_decision(&server, &space, &request, not_yet).await;
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_success(&output);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains(if not_yet {
                "answered not yet by"
            } else {
                "confirmed by"
            }),
            "{text}"
        );
        assert!(text.contains("on the step-up page · "), "{text}");
        if not_yet {
            assert!(text.contains(": The EU page isn't live"), "{text}");
        }
    }
}

#[cfg_attr(target_os = "macos", ignore = "webbrowser ignores BROWSER on macOS")]
#[tokio::test]
async fn goal_confirm_stops_when_its_request_closes() {
    for archived in [false, true] {
        let (server, space, request) = claimed_confirmation().await;
        let (opener, marker) = server.browser_opener();
        let child = server
            .cli(&[
                "request",
                "confirm",
                request["key"].as_str().unwrap(),
                "--space",
                &space,
                "--json",
            ])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        server.wait_for_browser_url(&marker).await;
        if archived {
            assert_success(&server.run(&["space", "archive", &space, "--yes"]).await);
        } else {
            assert_success(
                &server
                    .run(&[
                        "goal",
                        "check",
                        "G-1",
                        "C-1",
                        "--fail",
                        "--evidence",
                        "https://ci.example.com/runs/2",
                        "--wording-version",
                        "1",
                        "--space",
                        &space,
                    ])
                    .await,
            );
        }
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        let problem: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        assert_eq!(
            problem["code"],
            if archived {
                "request.already_withdrawn"
            } else {
                "request.already_stale"
            },
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires its goal records, responses and terminal handles."
)]
async fn asking_goal(
    server: &Server,
    args: &[&str],
) -> (Child, File, Lines<BufReader<ChildStderr>>) {
    let (mut child, keyboard) = terminal(server, args);
    let mut shown = BufReader::new(child.stderr.take().unwrap()).lines();
    let asked = async { while !shown.next_line().await.unwrap().unwrap().ends_with("[y/N]") {} };
    timeout(WAIT, asked).await.unwrap();
    (child, keyboard, shown)
}

#[tokio::test]
async fn goal_confirm_does_not_replay_another_runs_completed_receipt() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    pass_and_read_request(&server, &space).await;
    let args = ["goal", "confirm", "G-1", "--space", &space, "--json"];
    let (mut first, mut keyboard, _shown) = asking_goal(&server, &args).await;
    assert_success(&terminal_answer(&server, &args, b"y\n").await);
    assert_success(&goal_command(&server, &space, "reopen", &[]).await);
    pass_and_read_request(&server, &space).await;
    keyboard.write_all(b"y\n").unwrap();
    let status = timeout(WAIT, first.wait()).await.unwrap().unwrap();
    assert_eq!(status.code(), Some(1));
    assert_eq!(
        get(&server, &format!("{}/goals/G-1", space_path(&space))).await["state"],
        "active"
    );
    assert_eq!(server.credentials()["pending"], json!([]));
}

#[tokio::test]
async fn goal_confirm_cancellation_keeps_another_runs_lost_reply_target() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    assert_success(&set(server, &space, &["--check", "Ready"]).await);
    pass_and_read_request(server, &space).await;
    let args = ["goal", "confirm", "G-1", "--space", &space, "--json"];
    let (mut first, mut keyboard, _shown) = asking_goal(server, &args).await;
    let (mut other, mut answer, _preview) = asking_goal(server, &args).await;
    proxy.fault.store(LOSE_REQUEST_WRITE, Ordering::SeqCst);
    answer.write_all(b"y\n").unwrap();
    let lost = timeout(WAIT, other.wait()).await.unwrap().unwrap();
    assert_eq!(lost.code(), Some(8));
    let pending = server.credentials()["pending"].clone();
    keyboard.write_all(b"n\n").unwrap();
    let cancelled = timeout(WAIT, first.wait()).await.unwrap().unwrap();
    assert_eq!(cancelled.code(), Some(2));
    let kept = server.credentials()["pending"].clone();
    let again = server.run(&args).await;
    assert_success(&again);
    assert_eq!(kept, pending);
    assert_eq!(server.credentials()["pending"], json!([]));
}

#[tokio::test]
async fn goal_context_and_binding_from_the_terminal() {
    let (server, space, _) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    for (verb, suffix) in [
        ("bearings", "bearings"),
        ("dead-ends", "dead-ends"),
        ("done-condition", "done-condition"),
    ] {
        let output = goal_command(&server, &space, verb, &["--json"]).await;
        assert_success(&output);
        assert_eq!(
            body(&output),
            get(
                &server,
                &format!("{}/goals/G-1/{suffix}", space_path(&space))
            )
            .await
        );
    }
    let token = server.agent("Quill").await;
    let id = find_agent_id(&server, "Quill").await;
    let env = agent_shell(&server, Some(&token), (Some(&id), Some(&space)), "bearings").await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let output = run_shell(
        &server,
        &env,
        &[
            "goal",
            "bind",
            "G-1",
            "--goal-mode",
            "Finish the export",
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    let bound = body(&output);
    assert_eq!(
        bound["goal_mode"],
        get(&server, &format!("{}/goals/G-1", space_path(&space))).await["pursuer"]["goal_mode"]
    );
    let human = goal_command(&server, &space, "done-condition", &[]).await;
    assert_success(&human);
    assert_eq!(
        String::from_utf8_lossy(&human.stdout).trim_end_matches('\n'),
        get(
            &server,
            &format!("{}/goals/G-1/done-condition", space_path(&space))
        )
        .await["text"]
            .as_str()
            .unwrap()
    );
}

#[tokio::test]
async fn goal_decisions_without_requests_print_the_link_and_exit_five() {
    let server = Server::signed_in_with(json!({"release":{"achievement_requests":false}})).await;
    let space = create(&server, "Team").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let pass = [
        "C-1",
        "--pass",
        "--evidence",
        "https://ci.example.com/runs/1",
        "--wording-version",
        "1",
    ];
    assert_success(&goal_command(&server, &space, "check", &pass).await);
    for (verb, flags) in [
        ("confirm", vec!["--yes"]),
        ("not-yet", vec!["--reason", "Review pending"]),
    ] {
        let output = goal_command(&server, &space, verb, &flags).await;
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("/g/"),
            "{output:?}"
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario command must complete successfully"
)]
async fn spend_shell(server: &Server, env: &[(String, String)], args: &[&str]) -> Output {
    let mut command = server.cli(args);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().await.unwrap()
}

#[tokio::test]
async fn goal_spend_from_the_terminal_records_the_report() {
    let (server, space, token) = task_context().await;
    assert_success(
        &set(
            &server,
            &space,
            &["--check", "The launch opens", "--budget", "$400"],
        )
        .await,
    );
    let id = find_agent_id(&server, "Task agent").await;
    let env = agent_shell(&server, Some(&token), (Some(&id), Some(&space)), "spend").await;
    assert_success(&spend_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let output = spend_shell(
        &server,
        &env,
        &[
            "goal", "spend", "G-1", "--amount", "410", "--unit", "usd", "--basis", "metered",
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    assert_eq!(body(&output)["amount"], 410.0);
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(goal["spend"]["words"], "Spend $410 of $400");
    assert_eq!(goal["health"]["health"], "off_track");
    let shown = spend_shell(&server, &env, &["goal", "show", "G-1"]).await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("Spend $410 of $400"));
}

#[tokio::test]
async fn task_finish_from_the_terminal_reports_spend_and_requires_a_headline() {
    let (server, space, token) = task_context().await;
    assert_success(
        &set(
            &server,
            &space,
            &["--check", "The launch opens", "--budget", "$400"],
        )
        .await,
    );
    let task = server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title":"Draft launch", "goal":"G-1"}),
            token["access_token"].as_str(),
        )
        .await;
    let task = task["task_id"].as_str().unwrap();
    let id = find_agent_id(&server, "Task agent").await;
    let env = agent_shell(
        &server,
        Some(&token),
        (Some(&id), Some(&space)),
        "finish-spend",
    )
    .await;
    let output = spend_shell(
        &server,
        &env,
        &["task", "finish", task, "--state", "done", "--json"],
    )
    .await;
    assert_json_error(&output, 2, "validation.failed");
    let output = spend_shell(
        &server,
        &env,
        &[
            "task",
            "finish",
            task,
            "--state",
            "done",
            "--headline",
            "Launch shipped",
            "--spend-amount",
            "25",
            "--spend-unit",
            "usd",
            "--spend-basis",
            "metered",
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    assert_eq!(body(&output)["state"], "done");
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(goal["spend"]["total"]["amount"], 25.0);
}

#[tokio::test]
async fn task_finish_ignores_null_spend_and_refuses_non_object_spend() {
    let (server, space, token) = task_context().await;
    let task = server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title":"Draft launch"}),
            token["access_token"].as_str(),
        )
        .await;
    let task = task["task_id"].as_str().unwrap();
    let id = find_agent_id(&server, "Task agent").await;
    let env = agent_shell(
        &server,
        Some(&token),
        (Some(&id), Some(&space)),
        "null-spend",
    )
    .await;
    let bad_file = server.directory.path().join("finish-bad-spend.json");
    fs::write(&bad_file, json!({"spend": "bad"}).to_string()).unwrap();
    let bad = spend_shell(
        &server,
        &env,
        &[
            "task",
            "finish",
            task,
            "--state",
            "done",
            "--headline",
            "Launch shipped",
            "--body-file",
            bad_file.to_str().unwrap(),
            "--json",
        ],
    )
    .await;
    assert_eq!(bad.status.code(), Some(2));
    let null_file = server.directory.path().join("finish-null-spend.json");
    fs::write(&null_file, json!({"spend": null}).to_string()).unwrap();
    let output = spend_shell(
        &server,
        &env,
        &[
            "task",
            "finish",
            task,
            "--state",
            "done",
            "--headline",
            "Launch shipped",
            "--body-file",
            null_file.to_str().unwrap(),
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    assert_eq!(body(&output)["state"], "done");
}

#[tokio::test]
async fn goal_change_proposal_waits_for_request_approval() {
    let server = Server::signed_in().await;
    let space = create(&server, "Launch proposals").await;
    let flags = ["--check", "Ready", "--evidence", "Report"];
    assert_success(&set(&server, &space, &flags).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "change-proposal",
    )
    .await;
    let proposed = run_shell(
        &server,
        &env,
        &[
            "goal",
            "propose",
            "G-1",
            "--space",
            &space,
            "--edit-check",
            "C-1",
            "--kind",
            "pass_fail",
            "--outcome",
            "Ship a smaller release",
            "--inferred",
            "outcome",
            "--rationale",
            "Keep the release focused",
            "--json",
        ],
    )
    .await;
    assert_success(&proposed);
    let goal = body(&proposed);
    assert_eq!(goal["terms"]["version"], 1);
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    let approved = server
        .run(&["request", "approve", key, "--space", &space, "--json"])
        .await;
    assert_success(&approved);
    assert_eq!(body(&approved)["terms"]["version"], 2);
}
#[tokio::test]
async fn goal_check_attaches_file_shows_attached_to_and_removes() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Sign-off attached"]).await);
    let file_path = server.directory.path().join("sign-off.txt");
    fs::write(&file_path, b"signed off by team").unwrap();
    let attached = check_goal(
        &server,
        &space,
        "C-1",
        &["--pass", "--file", file_path.to_str().unwrap(), "--json"],
    )
    .await;
    assert_success(&attached);
    let key = body(&attached)["finding"]["evidence"]["file"]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let shown = server.run(&["file", "show", &key, "--space", &space]).await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("Attached to: G-1 · C-1 by "), "{text}");

    let removed = server
        .run(&["file", "remove", &key, "--space", &space, "--yes"])
        .await;
    assert_success(&removed);
    let removed_text = String::from_utf8_lossy(&removed.stdout);
    assert!(removed_text.contains("removed by "), "{removed_text}");

    // Repeating file remove --yes on an existing tombstone resolves IDs via preview and succeeds.
    let removed_again = server
        .run(&["file", "remove", &key, "--space", &space, "--yes"])
        .await;
    assert_success(&removed_again);
    let again_text = String::from_utf8_lossy(&removed_again.stdout);
    assert!(again_text.contains("removed by "), "{again_text}");
}

#[tokio::test]
async fn goal_update_from_the_terminal_links_its_body_and_prints_the_answer() {
    let (server, space, token) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "The launch opens"]).await);
    let id = find_agent_id(&server, "Task agent").await;
    let env = agent_shell(&server, Some(&token), (Some(&id), Some(&space)), "update").await;
    assert_success(&spend_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let file = server.directory.path().join("update.json");
    fs::write(&file,json!({"plan":"Review the rollout","verified":[{"check":"C-1","text":"The launch opens in the browser"}],"remaining":"Peer review","next":"Ask for review","results":[]}).to_string()).unwrap();
    let path = file.to_string_lossy();
    let output = spend_shell(
        &server,
        &env,
        &[
            "goal",
            "update",
            "G-1",
            "--headline",
            "Launch ready",
            "--health",
            "on_track",
            "--body-file",
            path.as_ref(),
            "--json",
        ],
    )
    .await;
    assert_success(&output);
    let answer = body(&output);
    assert_eq!(answer["period"], 1);
    assert_eq!(answer["counts"]["rounds"], 0);
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(goal["latest_update"]["plan"], "Review the rollout");
    assert_eq!(goal["next_update_due"], answer["next_update_due"]);
    let shown = spend_shell(
        &server,
        &env,
        &[
            "goal",
            "update",
            "G-1",
            "--headline",
            "Review complete",
            "--health",
            "on_track",
        ],
    )
    .await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).contains("Update recorded"));
}

#[tokio::test]
async fn goal_change_relay_infers_version_without_decision_controls() {
    let server = Server::signed_in().await;
    let space = create(&server, "Launch relay").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let proposer = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "proposer",
    )
    .await;
    let proposed = run_shell(
        &server,
        &proposer,
        &[
            "goal",
            "propose",
            "G-1",
            "--title",
            "Small launch",
            "--rationale",
            "Keep scope focused",
            "--json",
        ],
    )
    .await;
    assert_success(&proposed);
    let goal = body(&proposed);
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    let tokens = server.agent("Juno").await;
    let agent_id = find_agent_id(&server, "Juno").await;
    let relayer = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "relayer",
    )
    .await;
    let detail = run_shell(&server, &relayer, &["request", "show", key, "--json"]).await;
    assert_success(&detail);
    assert_eq!(body(&detail)["decisions"], json!([]));
    let approved = run_shell(
        &server,
        &relayer,
        &[
            "goal",
            "approve",
            "G-1",
            "--quote",
            "Approve the smaller launch",
            "--json",
        ],
    )
    .await;
    assert_success(&approved);
    let saved = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(saved["terms"]["version"], 2);
    assert_eq!(saved["title"], "Small launch");
}

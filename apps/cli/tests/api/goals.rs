use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::fs::{self};
use std::process::Output;
use uuid::Uuid;

use crate::agent_shell::{agent_shell, find_agent_id, run_shell};
use crate::helpers::{
    PASSWORD, SECOND_USERNAME, Server, assert_json_error, assert_success, body, create,
    knowledge_context, list_items, next_command, run_confirmed, space_path, task_context,
};

#[tokio::test]
async fn goal_standing_and_period_spend_from_terminal() {
    let (server, space, agent) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let converted = server
        .run(&[
            "goal", "standing", "G-1", "--space", &space, "--period", "week", "--json",
        ])
        .await;
    assert_success(&converted);
    assert_eq!(body(&converted)["kind"], "standing");
    let path = format!("{}/goals/G-1", space_path(&space));
    let pursued = server
        .json(
            Method::POST,
            &format!("{path}/pursue"),
            json!(null),
            agent["access_token"].as_str(),
        )
        .await;
    let id = pursued["pursuer"]["agent"]["id"].as_str().unwrap();
    let env = agent_shell(
        &server,
        Some(&agent),
        (Some(id), Some(&space)),
        "standing-spend",
    )
    .await;
    assert_success(
        &run_shell(
            &server,
            &env,
            &[
                "goal",
                "spend",
                "G-1",
                "--amount",
                "10",
                "--unit",
                "usd",
                "--basis",
                "estimated",
                "--spend-period",
                "1",
                "--spend-period-amount",
                "10",
            ],
        )
        .await,
    );
    assert_eq!(
        get(&server, &path).await["spend"]["other_units"][0]["amount"].as_f64(),
        Some(10.0)
    );
}

#[tokio::test]
async fn goal_ask_sponsor_opens_question() {
    let (server, space, agent) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let path = format!("{}/goals/G-1", space_path(&space));
    server
        .json(
            Method::POST,
            &format!("{path}/pursue"),
            json!(null),
            agent["access_token"].as_str(),
        )
        .await;
    let id = find_agent_id(&server, "Task agent").await;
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
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    let asked = server
        .run_as(
            SECOND_USERNAME,
            &[
                "goal",
                "ask-sponsor",
                "G-1",
                "--space",
                &space,
                "--agent",
                &id,
                "--words",
                "Can we review the release route?",
                "--json",
            ],
        )
        .await;
    assert_success(&asked);
    let question = body(&asked);
    assert_eq!(question["kind"], "question");
    assert_eq!(question["target"]["key"], "G-1");
    assert_eq!(
        question["words"]["question"],
        "Can we review the release route?"
    );
}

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

pub(super) async fn set(server: &Server, space: &str, flags: &[&str]) -> Output {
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
    assert_drop_and_reopen_goal(&server, &space).await;
}

async fn assert_drop_and_reopen_goal(server: &Server, space: &str) {
    assert_json_error(
        &goal_command(
            server,
            space,
            "drop",
            &[
                "--reason",
                "Partner pulled out",
                "--revision",
                "1",
                "--yes",
                "--json",
            ],
        )
        .await,
        1,
        "goal.version_changed",
    );
    assert_goal_current(server, space, 4, "active").await;
    let dropped = goal_command(
        server,
        space,
        "drop",
        &["--reason", "Partner pulled out", "--yes"],
    )
    .await;
    assert_success(&dropped);
    assert!(String::from_utf8_lossy(&dropped.stdout).contains("Dropped: 'Partner pulled out'"));
    assert_goal_current(server, space, 4, "dropped").await;
    let reopened = goal_command(server, space, "reopen", &[]).await;
    assert_success(&reopened);
    assert!(String::from_utf8_lossy(&reopened.stdout).contains(" · Active · "));
    assert_goal_current(server, space, 5, "active").await;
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
    assert_json_error(
        &goal_command(
            &server,
            &space,
            "not-yet",
            &["--reason", "No EU page", "--revision", "1", "--json"],
        )
        .await,
        1,
        "goal.version_changed",
    );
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
    assert!(!text.contains(") · verifying G-1 since "), "{text}");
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
    let target = ["--target", "Load time [p95] at most 120 ms from 180 ms"];
    let judgment = ["--check", "Reads right", "--decided-by", SECOND_USERNAME];
    let checks = [&target[..], &judgment[..], &["--check", "Legal agrees"]].concat();
    let recorded = set(&server, &space, &checks).await;
    assert_success(&recorded);
    let receipt = String::from_utf8_lossy(&recorded.stdout);
    assert!(
        receipt.contains(r"C-1 · Load time \[p95\] at most 120 ms · "),
        "{receipt}"
    );
    assert!(
        receipt.contains("  Target: Load time [p95]: 180"),
        "{receipt}"
    );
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
    assert_findings_refused(&server, &space).await;
}

async fn assert_findings_refused(server: &Server, space: &str) {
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
        assert_json_error(&check_goal(server, space, check, &flags).await, exit, code);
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
    assert_cli_pursue_outline(server, &env_l, &out).await;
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

async fn assert_cli_pursue_outline(server: &Server, env: &[(String, String)], out: &str) {
    assert!(out.contains("Chapter 1 · "), "{out}");
    assert!(!out.contains("G-1 · terms v1"), "{out}");
    let pursued_json = run_shell(server, env, &["goal", "pursue", "G-1", "--json"]).await;
    assert_success(&pursued_json);
    let pursued_body = body(&pursued_json);
    let outline_text = pursued_body["outline"]["text"].as_str().unwrap_or_default();
    let bearings_text = pursued_body["bearings"]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(!outline_text.is_empty(), "{pursued_body}");
    assert!(!bearings_text.is_empty(), "{pursued_body}");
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
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("inferred"));
    assert_eq!(text.matches("Proposed by").count(), 1, "{text}");
    assert_json_error(
        &run_shell(&server, &env, &["goal", "pursue", "G-1", "--json"]).await,
        1,
        "goal.state_invalid",
    );
    let key = goal["proposed"]["request"]["key"].as_str().unwrap();
    let revision = ["request", "revise", key, "--outcome", "Ship v2", "--json"];
    assert_success(&run_shell(&server, &env, &revision).await);
    let approval = [
        "request",
        "approve",
        key,
        "--space",
        &space,
        "--due",
        "2099-12-30",
    ];
    assert_success(&goal_command(&server, &space, "show", &[]).await);
    assert_success(&server.run(&approval).await);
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
    let args = [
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
    ];
    let proposal = run_shell(&server, &env, &args).await;
    assert_success(&proposal);
    assert_success(&run_confirmed(&server, &["space", "archive", &space]).await);
    assert_success(&server.run(&["space", "restore", &space]).await);
    assert_json_error(
        &goal_command(&server, &space, "approve", &["--json"]).await,
        1,
        "request.already_withdrawn",
    );
    let path = space_path(&space);
    let prompt = get(&server, &format!("{path}/join-prompt?tool=other")).await;
    server
        .json(
            Method::POST,
            &format!("{path}/join"),
            json!({"name":"Harbor", "code":prompt["join_code"]}),
            tokens["access_token"].as_str(),
        )
        .await;
    assert_success(&run_shell(&server, &env, &args).await);
    assert_success(
        &server
            .run(&["goal", "show", "G-2", "--space", &space])
            .await,
    );
    let approved = server
        .run(&["goal", "approve", "G-2", "--space", &space, "--json"])
        .await;
    assert_success(&approved);
    assert_eq!(body(&approved)["state"], "active");
    let read = server
        .run(&["request", "show", "R-2", "--space", &space, "--json"])
        .await;
    assert_success(&read);
    assert_eq!(body(&read)["requester_agent_name"], "Harbor");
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
async fn file_remove_refuses_versioned_short_link() {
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
    let shown = server
        .run(&["file", "show", &key, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    let short_link = body(&shown)["short_link"].as_str().unwrap().to_owned();
    let versioned = format!("{short_link}?v=1");
    let refused = server.run(&["file", "remove", &versioned, "--yes"]).await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("version 1"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    let still_there = server
        .run(&["file", "show", &key, "--space", &space, "--json"])
        .await;
    assert_success(&still_there);
    assert!(body(&still_there)["tombstone"].is_null());
}

#[tokio::test]
async fn goal_history_prints_chapters_and_json_events() {
    let (server, space, token) = task_context().await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    let id = find_agent_id(&server, "Task agent").await;
    let env = agent_shell(&server, Some(&token), (Some(&id), Some(&space)), "history").await;
    assert_success(&spend_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let update = [
        "goal",
        "update",
        "G-1",
        "--headline",
        "Ready",
        "--health",
        "on_track",
    ];
    assert_success(&spend_shell(&server, &env, &update).await);
    let path = format!("{}/goals/G-1/history?limit=1", space_path(&space));
    let web = get(&server, &path).await;
    let output = goal_command(&server, &space, "history", &["--limit", "1", "--json"]).await;
    assert_success(&output);
    assert_eq!(list_items(&output)[0], web);
    assert!(
        next_command(&output)
            .unwrap()
            .starts_with("lorebay goal history ")
    );
    let cursor = web["next_cursor"].as_str().unwrap();
    let older = goal_command(&server, &space, "history", &["--cursor", cursor, "--json"]).await;
    assert_success(&older);
    assert_eq!(body(&older)["items"][0]["number"], 1);
    let text = goal_command(&server, &space, "history", &["--chapter", "1"]).await;
    assert_success(&text);
    let shown = String::from_utf8_lossy(&text.stdout);
    assert!(shown.contains("Chapter 1"));
    assert!(shown.contains("Terms v1"));
}

#[tokio::test]
async fn goal_change_proposal_waits_for_request_approval() {
    let server = Server::signed_in().await;
    let space = create(&server, "Launch proposals").await;
    let flags = ["--check", "Ready", "--evidence", "Report"];
    assert_success(&set(&server, &space, &flags).await);
    let goal = propose_goal_change(
        &server,
        &space,
        "change-proposal",
        &[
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
        ],
    )
    .await;
    assert_eq!(goal["terms"]["version"], 1);
    let unseen = goal_command(&server, &space, "approve", &["--json"]).await;
    assert_eq!(unseen.status.code(), Some(2));
    let problem: Value = serde_json::from_slice(&unseen.stderr).unwrap();
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("Review this proposal")
    );
    assert_eq!(problem["preview"]["status"], "pending");
    assert_eq!(
        get(&server, &format!("{}/goals/G-1", space_path(&space))).await["terms"]["version"],
        1
    );
    let approved = goal_command(&server, &space, "approve", &[]).await;
    assert_success(&approved);
    let text = String::from_utf8_lossy(&approved.stdout);
    assert!(
        text.contains("Approved change of G-1 at version 1"),
        "{text}"
    );
    assert_eq!(
        get(&server, &format!("{}/goals/G-1", space_path(&space))).await["terms"]["version"],
        2
    );
}

#[tokio::test]
async fn goal_approval_refuses_a_replacement_with_the_same_version() {
    let server = Server::signed_in().await;
    let space = create(&server, "Replacement proposal").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "replacement",
    )
    .await;
    let proposal = [
        "goal",
        "propose",
        "G-1",
        "--title",
        "Small launch",
        "--rationale",
        "Focus",
        "--json",
    ];
    let first = run_shell(&server, &env, &proposal).await;
    assert_success(&first);
    let first = body(&first);
    let key = first["waiting"][0]["request"]["key"].as_str().unwrap();
    assert_success(
        &server
            .run(&["request", "show", key, "--space", &space])
            .await,
    );
    assert_success(&run_shell(&server, &env, &["request", "withdraw", key, "--json"]).await);
    let replacement = run_shell(&server, &env, &proposal).await;
    assert_success(&replacement);
    let replacement = body(&replacement);
    let id = replacement["waiting"][0]["request"]["id"].as_str().unwrap();
    let refused = goal_command(&server, &space, "approve", &["--version", "1", "--json"]).await;
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(
        get(&server, &format!("{}/requests/{id}", space_path(&space))).await["status"],
        "pending"
    );
    assert_eq!(
        get(&server, &format!("{}/goals/G-1", space_path(&space))).await["terms"]["version"],
        1
    );
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    let mark = problem["preview"]["approval_version"].as_str().unwrap();
    let approved = server
        .run(&[
            "request",
            "approve",
            id,
            "--space",
            &space,
            "--version",
            mark,
        ])
        .await;
    assert_success(&approved);
}

#[tokio::test]
async fn request_show_displays_goal_change_proposal_fields() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready", "--check", "Other"]).await);
    let member = ["member", "add", SECOND_USERNAME, "--role", "contributor"];
    assert_success(
        &server
            .run(&[member.as_slice(), &["--space", &space]].concat())
            .await,
    );
    assert_success(&check_goal(&server, &space, "C-1", &["--pass"]).await);
    let args = [
        ["--outcome", "Ship a smaller release"],
        ["--inferred", "outcome"],
        ["--gate", "Before publishing"],
        ["--person", SECOND_USERNAME],
        ["--target", "Load time at most 120 ms from 180 ms"],
        ["--evidence", "Trace"],
        ["--edit-check", "C-1"],
        ["--kind", "judgment"],
        ["--decided-by", SECOND_USERNAME],
        ["--wording", "Ready to ship"],
        ["--rationale", "Keep the release focused"],
    ]
    .concat();
    let goal = propose_goal_change(&server, &space, "change-fields", &args).await;
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    let shown = show_request_text(&server, &space, key).await;
    let reset =
        shown.contains("C-1: passed → not_checked (passed ") && shown.contains(" on version 1)");
    assert!(shown.contains("Effects:") && reset, "{shown}");
    for expected in [
        "Asked by: Harbor",
        "Goal: G-1 (terms v1)",
        "Rationale: Keep the release focused",
        "Outcome: Launch the partner program → [inferred: Ship a smaller release]",
        "Add gate: Before publishing · makes it harder",
        "C-1 kind: pass_fail → judgment",
        "Add C-3: [inferred: Load time at most 120 ms] · makes it harder",
        "C-3 evidence:  → Trace",
        "C-3 kind:  → target",
        "C-3 target:  → Load time: 180 → 120 ms (at_most)",
        "If approved:",
        "C-1 · Ready to ship · passed ",
        "on version 1 · wording version 2 · not checked · user-two decides",
        "C-3 · [inferred: Load time at most 120 ms] · No reading yet · at most 120 ms · wording version 2",
        "  Evidence: Trace",
        "  Target: Load time: 180.0 → 120.0 ms (at most)",
        "1. Before publishing · asks user-two",
        "New · no agent yet",
    ] {
        assert!(shown.contains(expected), "{shown}");
    }
    assert!(!shown.contains("Proposed goal"), "{shown}");
}

#[tokio::test]
async fn request_show_displays_goal_drop() {
    let (server, space, dropped) = propose_goal_drop_with_plan().await;
    let key = dropped["waiting"][0]["request"]["key"].as_str().unwrap();
    let text = show_request_text(&server, &space, key).await;
    for expected in [
        "Asked by: Harbor",
        "Drop G-1: Partner paused",
        "Effects:",
        "Takes Harbor off G-1",
        "1 planned task",
    ] {
        assert!(text.contains(expected), "{text}");
    }
}

#[tokio::test]
async fn request_show_displays_stale_goal_change_reason() {
    let server = Server::signed_in().await;
    let space = create(&server, "Stale goal change").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let goal = propose_goal_change(
        &server,
        &space,
        "stale-change",
        &["--title", "Small launch", "--rationale", "Focus scope"],
    )
    .await;
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    let due = [
        "goal",
        "change",
        "G-1",
        "--space",
        &space,
        "--due",
        "2099-12-01",
    ];
    assert_success(&server.run(&due).await);
    let text = show_request_text(&server, &space, key).await;
    assert!(text.contains("Status: stale: G-1 is at terms v2"), "{text}");
    assert!(!text.contains("Entry was removed"), "{text}");
    assert!(!text.contains("Waits on: Unassigned"), "{text}");
}

pub(super) async fn propose_goal_change(
    server: &Server,
    space: &str,
    name: &str,
    flags: &[&str],
) -> Value {
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(server, "Harbor").await;
    let env = agent_shell(server, Some(&tokens), (Some(&agent_id), Some(space)), name).await;
    let mut args = vec!["goal", "propose", "G-1", "--space", space];
    args.extend_from_slice(flags);
    args.push("--json");
    let proposed = run_shell(server, &env, &args).await;
    assert_success(&proposed);
    body(&proposed)
}

async fn show_request_text(server: &Server, space: &str, key: &str) -> String {
    let shown = server
        .run(&["request", "show", key, "--space", space])
        .await;
    assert_success(&shown);
    String::from_utf8_lossy(&shown.stdout).into_owned()
}

async fn propose_goal_drop_with_plan() -> (Server, String, Value) {
    let server = Server::signed_in().await;
    let space = create(&server, "Proposal display").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let (tokens, id) = (
        server.agent("Harbor").await,
        find_agent_id(&server, "Harbor").await,
    );
    let env = agent_shell(&server, Some(&tokens), (Some(&id), Some(&space)), "drop").await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let file = server.directory.path().join("plan-drop.json");
    let plan = json!({"base":0,"items":[{"title":"Prep","brief":"Prep.","verifies":["C-1"]}]});
    assert!(fs::write(&file, plan.to_string()).is_ok());
    let path = file.to_string_lossy();
    let plan = [
        "goal",
        "plan",
        "G-1",
        "--reason",
        "Plan",
        "--body-file",
        &path,
    ];
    assert_success(&run_shell(&server, &env, &plan).await);
    let drop = [
        "goal",
        "propose",
        "G-1",
        "--drop",
        "Partner paused",
        "--rationale",
        "No longer needed",
        "--json",
    ];
    let dropped = run_shell(&server, &env, &drop).await;
    assert_success(&dropped);
    (server, space, body(&dropped))
}

#[tokio::test]
async fn goal_change_relay_infers_version_without_decision_controls() {
    let (server, space, _) = relayed_goal_change("approve", &[]).await.unwrap();
    let saved = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    assert_eq!(saved["terms"]["version"], 2);
    assert_eq!(saved["title"], "Small launch");
}

#[tokio::test]
async fn request_not_me_names_a_relayed_goal_approval() {
    let (server, space, key) = relayed_goal_change("approve", &[]).await.unwrap();
    let undone = server
        .run(&["request", "not-me", &key, "--space", &space, "--yes"])
        .await;
    assert_success(&undone);
    let text = String::from_utf8_lossy(&undone.stdout);
    assert!(
        text.starts_with(&format!("{key}'s approval was taken back.\n")),
        "{text}"
    );
}

#[tokio::test]
async fn request_not_me_names_a_relayed_goal_decline() {
    let (server, space, key) =
        relayed_goal_change("decline", &["--reason", "Keep the current scope"])
            .await
            .unwrap();
    let undone = server
        .run(&["request", "not-me", &key, "--space", &space, "--yes"])
        .await;
    assert_success(&undone);
    let text = String::from_utf8_lossy(&undone.stdout);
    assert!(
        text.starts_with(&format!("{key}'s decline was taken back.\n")),
        "{text}"
    );
}

#[tokio::test]
async fn request_not_me_names_a_relayed_goal_dismissal_with_a_reason() {
    let (server, space, original) = relayed_goal_change("approve", &[]).await.unwrap();
    assert_success(&goal_command(&server, &space, "change", &["--cadence", "monthly"]).await);
    assert_success(
        &server
            .run(&["request", "not-me", &original, "--space", &space, "--yes"])
            .await,
    );
    let goal = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    let key = goal["waiting"][0]["request"]["key"].as_str().unwrap();
    let tokens = server.agent("Scout").await;
    let agent = find_agent_id(&server, "Scout").await;
    let relayer = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent), Some(&space)),
        "dismiss-reversal",
    )
    .await;
    let declined = run_shell(
        &server,
        &relayer,
        &[
            "goal",
            "decline",
            "G-1",
            "--reason",
            "Keep the shorter title",
            "--quote",
            "Keep the shorter title",
            "--json",
        ],
    )
    .await;
    assert_success(&declined);
    let undone = server
        .run(&["request", "not-me", key, "--space", &space, "--yes"])
        .await;
    assert_success(&undone);
    let text = String::from_utf8_lossy(&undone.stdout);
    assert!(
        text.starts_with(&format!("{key}'s dismissal was taken back.\n")),
        "{text}"
    );
}

async fn relayed_goal_change(
    decision: &str,
    options: &[&str],
) -> serde_json::Result<(Server, String, String)> {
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
    let key: String = serde_json::from_value(goal["waiting"][0]["request"]["key"].clone())?;
    let tokens = server.agent("Juno").await;
    let agent_id = find_agent_id(&server, "Juno").await;
    let relayer = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "relayer",
    )
    .await;
    let detail = run_shell(&server, &relayer, &["request", "show", &key, "--json"]).await;
    assert_success(&detail);
    assert_eq!(body(&detail)["decisions"], json!([]));
    let mut args = vec![
        "goal",
        decision,
        "G-1",
        "--quote",
        "I have decided",
        "--json",
    ];
    args.extend_from_slice(options);
    let decided = run_shell(&server, &relayer, &args).await;
    assert_success(&decided);
    Ok((server, space, key))
}

#[tokio::test]
async fn goal_and_request_acknowledge_block_from_the_terminal() {
    let server = Server::signed_in().await;
    let space = create(&server, "Ops").await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    let token = server.agent("Quill").await;
    let id = find_agent_id(&server, "Quill").await;
    let env = agent_shell(&server, Some(&token), (Some(&id), Some(&space)), "ack").await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);
    let path = format!("{}/goals/G-1", space_path(&space));
    let goal = get(&server, &path).await;
    let owner = goal["owner"]["id"].as_str().unwrap();
    assert_success(
        &run_shell(
            &server,
            &env,
            &[
                "goal",
                "block",
                "G-1",
                "--on",
                owner,
                "--needs",
                "Vendor login",
            ],
        )
        .await,
    );
    let blocked = get(&server, &path).await;
    let key = blocked["waiting"][0]["request"]["key"].as_str().unwrap();
    let by = "2099-12-30T12:00:00Z";
    let output = server
        .run(&[
            "request", "ack", key, "--space", &space, "--by", by, "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(
        body(&output)["waiting"][0]["seen"],
        "Seen · by Dec 30, 12:00 PM UTC"
    );
    assert_success(
        &server
            .run(&[
                "goal",
                "ack",
                "G-1",
                "--space",
                &space,
                "--by",
                "2099-12-31T12:00:00Z",
            ])
            .await,
    );
    assert_eq!(
        get(&server, &path).await["waiting"][0]["seen"],
        "Seen · by Dec 31, 12:00 PM UTC"
    );
}

#[tokio::test]
async fn goal_set_offer_to_and_request_accept_or_decline() {
    let (server, space) = knowledge_context().await;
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
    let flags = [
        "--check",
        "The release is usable",
        "--offer-to",
        SECOND_USERNAME,
    ];
    assert_success(&set(&server, &space, &flags).await);
    let offered = get(&server, &format!("{}/goals/G-1", space_path(&space))).await;
    let request = offered["waiting"][0]["request"]["key"].as_str().unwrap();
    let accepted = server
        .run_as(
            SECOND_USERNAME,
            &["request", "accept", request, "--space", &space, "--json"],
        )
        .await;
    assert_success(&accepted);
    assert_ne!(body(&accepted)["owner"]["id"], offered["owner"]["id"]);
    assert_success(&set(&server, &space, &flags).await);
    let declined = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "decline",
                "R-2",
                "--space",
                &space,
                "--text",
                "Capacity this week",
                "--json",
            ],
        )
        .await;
    assert_success(&declined);
    let kept = get(&server, &format!("{}/goals/G-2", space_path(&space))).await;
    assert_eq!(kept["owner"]["id"], offered["owner"]["id"]);
}

#[tokio::test]
async fn goal_decline_infers_change_version_while_offer_waits_on_another_member() {
    let (server, space) = knowledge_context().await;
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
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    assert_success(&goal_command(&server, &space, "offer", &["--to", SECOND_USERNAME]).await);
    let tokens = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&tokens),
        (Some(&agent_id), Some(&space)),
        "change-decline",
    )
    .await;
    let proposed = run_shell(
        &server,
        &env,
        &[
            "goal",
            "propose",
            "G-1",
            "--title",
            "Smaller release",
            "--rationale",
            "Keep scope focused",
            "--json",
        ],
    )
    .await;
    assert_success(&proposed);
    let proposed = body(&proposed);
    let key = &proposed["waiting"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "proposal")
        .unwrap()["request"]["key"];
    show_request_text(&server, &space, key.as_str().unwrap()).await;
    let declined = goal_command(
        &server,
        &space,
        "decline",
        &["--reason", "Keep the current scope", "--json"],
    )
    .await;
    assert_success(&declined);
    assert!(body(&declined)["changes_waiting"].is_null());
    assert_eq!(body(&declined)["waiting"][0]["kind"], "ownership");
}

#[tokio::test]
async fn goal_outline_prints_the_same_text_and_chapter_as_the_web_api() {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "The export opens"]).await);
    for chapter in [false, true] {
        let path = format!(
            "{}/goals/G-1/outline?text=true{}",
            space_path(&space),
            if chapter { "&chapter=1" } else { "" }
        );
        let web = get(&server, &path).await;
        let mut args = vec!["--json"];
        if chapter {
            args.extend(["--chapter", "1"]);
        }
        let output = goal_command(&server, &space, "outline", &args).await;
        assert_success(&output);
        assert_eq!(body(&output), web);
        let plain = goal_command(
            &server,
            &space,
            "outline",
            if chapter { &["--chapter", "1"] } else { &[] },
        )
        .await;
        assert_success(&plain);
        assert!(String::from_utf8_lossy(&plain.stdout).contains(web["text"].as_str().unwrap()));
    }
}

#[tokio::test]
async fn goal_suggestions_withdraw_read_back_correct_address_and_decline_work_from_cli() {
    let (server, space, agent_id, env, agent) = setup_cli_goal_suggestions().await;
    let s1 = server
        .run(&[
            "goal",
            "suggest",
            "G-1",
            "--space",
            &space,
            "--on",
            "G-1",
            "--words",
            "Withdraw me",
            "--json",
        ])
        .await;
    assert_success(&s1);
    let withdrawn = server
        .run(&[
            "goal",
            "withdraw",
            body(&s1)["short_link"].as_str().unwrap(),
        ])
        .await;
    assert_success(&withdrawn);
    assert!(String::from_utf8_lossy(&withdrawn.stdout).contains("withdrawn"));

    for words in ["Check readiness", "Include docs", "Keep plan"] {
        assert_success(
            &server
                .run(&[
                    "goal", "suggest", "G-1", "--space", &space, "--on", "D-1", "--words", words,
                ])
                .await,
        );
    }

    let arrivals = server
        .json(
            Method::GET,
            &format!("/v1/namespaces/team/agents/{agent_id}/arrivals"),
            Value::Null,
            agent["access_token"].as_str(),
        )
        .await;
    let keys: Vec<_> = arrivals["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "suggestion")
        .map(|item| item["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["S-2", "S-3", "S-4"]);
    assert_cli_goal_suggestion_open_and_next(&server, &env, &body(&s1)).await;
    assert_cli_goal_suggestion_responses(&server, &space, &env).await;
}

async fn assert_cli_goal_suggestion_open_and_next(
    server: &Server,
    env: &[(String, String)],
    sent: &Value,
) {
    let opened = server
        .run(&["open", sent["short_link"].as_str().unwrap_or_default()])
        .await;
    assert_success(&opened);
    let text = String::from_utf8_lossy(&opened.stdout);
    assert!(
        text.starts_with("S-1")
            && text
                .split_once("Withdraw me")
                .is_some_and(|(_, rest)| rest.contains("Launch the partner program")),
        "{text}"
    );
    assert!(text.contains("@1"), "{text}");
    let round = run_shell(
        server,
        env,
        &["goal", "round", "G-1", "--headline", "Review suggestions"],
    )
    .await;
    assert_success(&round);
    let text = String::from_utf8_lossy(&round.stdout);
    assert!(
        text.contains("Next: S-2 from ") && text.contains("is picked up and not yet read back."),
        "{text}"
    );
}

async fn setup_cli_goal_suggestions() -> (Server, String, String, Vec<(String, String)>, Value) {
    let (server, space) = knowledge_context().await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let agent = server.agent("Harbor").await;
    let agent_id = find_agent_id(&server, "Harbor").await;
    let env = agent_shell(
        &server,
        Some(&agent),
        (Some(&agent_id), Some(&space)),
        "goal-suggest",
    )
    .await;
    assert_success(&run_shell(&server, &env, &["goal", "pursue", "G-1"]).await);

    let round_body = json!({"decisions": [{"choice": "Keep scope"}]}).to_string();
    let round_file = server.directory.path().join("goal-round.json");
    assert!(fs::write(&round_file, round_body).is_ok());
    let round_out = run_shell(
        &server,
        &env,
        &[
            "goal",
            "round",
            "G-1",
            "--headline",
            "First round",
            "--body-file",
            round_file.to_string_lossy().as_ref(),
        ],
    )
    .await;
    assert_success(&round_out);
    (server, space, agent_id, env, agent)
}

async fn assert_cli_goal_suggestion_responses(
    server: &Server,
    space: &str,
    env: &[(String, String)],
) {
    let read_back = run_shell(
        server,
        env,
        &[
            "goal",
            "read-back",
            "S-2",
            "--as",
            "Restated readiness check",
        ],
    )
    .await;
    assert_success(&read_back);
    let corrected = server
        .run(&[
            "goal",
            "correct",
            "S-2",
            "--space",
            space,
            "--words",
            "Also include smoke",
        ])
        .await;
    assert_success(&corrected);
    let corrected_out = String::from_utf8_lossy(&corrected.stdout);
    assert!(corrected_out.contains("corrects S-2"), "{corrected_out}");

    let addressed = run_shell(server, env, &["goal", "address", "S-2", "--by", "D-1"]).await;
    assert_success(&addressed);
    let declined = run_shell(
        server,
        env,
        &[
            "goal",
            "decline-suggestion",
            "S-3",
            "--reason",
            "Out of scope",
        ],
    )
    .await;
    assert_success(&declined);

    let not_restated = run_shell(server, env, &["goal", "address", "S-4", "--by", "D-1"]).await;
    assert_success(&not_restated);
    let addressed_text = String::from_utf8_lossy(&not_restated.stdout);
    assert!(
        addressed_text.contains("didn't restate it first"),
        "{addressed_text}"
    );

    let shown = server.run(&["goal", "show", "G-1", "--space", space]).await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        text.contains("restated: Restated readiness check"),
        "{text}"
    );
    assert!(text.contains("corrects S-2"), "{text}");
    assert!(text.contains("didn't restate it first"), "{text}");
}

async fn complete_goal_approve_step_up(
    server: &Server,
    space: &str,
    req_id: &str,
) -> Result<(), reqwest::Error> {
    let session = server.web_session(&server.username).await;
    server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/step-ups",
            json!({
                "request": req_id,
                "decision": "approve",
                "version": 1,
                "password": PASSWORD,
            }),
            Some(&session),
        )
        .await;
    let approve_req = server
        .client
        .post(format!(
            "{}{}/goals/G-1/approve",
            server.internal_url,
            space_path(space)
        ))
        .bearer_auth(&session)
        .header("Lorebay-Client-Address", "127.0.0.1")
        .header("Lorebay-Channel", "step-up")
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"version": 1, "request": req_id}))
        .send()
        .await?;
    let status = approve_req.status();
    let body = approve_req.text().await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    Ok(())
}

#[tokio::test]
async fn goal_approve_hands_off_to_step_up_and_prints_receipt() {
    let server = Server::signed_in().await;
    let space = create(&server, "Goal approve step-up").await;
    assert_success(&set(&server, &space, &["--check", "Ready"]).await);
    let proposed = propose_goal_change(
        &server,
        &space,
        "approve-step-up",
        &[
            "--edit-check",
            "C-1",
            "--wording",
            "Ready and verified",
            "--rationale",
            "Clarify completion wording",
        ],
    )
    .await;
    let req_id = proposed["waiting"][0]["request"]["id"].as_str().unwrap();
    let req_key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    assert_success(
        &server
            .run(&["request", "show", req_key, "--space", &space])
            .await,
    );
    let req = get(
        &server,
        &format!("{}/requests/{req_id}", space_path(&space)),
    )
    .await;
    let short_link = req["short_link"].as_str().unwrap();
    let (opener, marker) = server.browser_opener();
    let no_wait = server
        .cli(&["goal", "approve", "G-1", "--space", &space, "--no-wait"])
        .env("BROWSER", &opener)
        .output()
        .await
        .unwrap();
    assert_eq!(no_wait.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&no_wait.stderr).contains(short_link));
    assert!(!marker.exists());
    let child = server
        .cli(&["goal", "approve", "G-1", "--space", &space])
        .env("BROWSER", &opener)
        .spawn()
        .unwrap();
    assert_eq!(server.wait_for_browser_url(&marker).await, short_link);
    complete_goal_approve_step_up(&server, &space, req_id)
        .await
        .unwrap();
    let output = child.wait_with_output().await.unwrap();
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!(
        "{req_key} approved · change of G-1 at version 1 by {} on the step-up page",
        server.username
    );
    assert!(stdout.contains(&expected), "{stdout}");
}

#[tokio::test]
async fn goal_decide_after_not_me_exits_without_opening_browser() {
    let (server, space, key) = relayed_goal_change("approve", &[]).await.unwrap();
    let undone = server
        .run(&["request", "not-me", &key, "--space", &space, "--yes"])
        .await;
    assert_success(&undone);
    assert_success(
        &server
            .run(&["request", "show", &key, "--space", &space])
            .await,
    );
    let (opener, marker) = server.browser_opener();
    let approve = server
        .cli(&["goal", "approve", "G-1", "--space", &space, "--json"])
        .env("BROWSER", &opener)
        .output()
        .await
        .unwrap();
    assert_eq!(approve.status.code(), Some(5));
    assert_eq!(body(&approve)["needs_click"], true);
    assert!(
        body(&approve)["detail"]
            .as_str()
            .unwrap()
            .contains("took this answer back")
    );
    assert!(!marker.exists());
    let decline = server
        .cli(&[
            "goal", "decline", "G-1", "--space", &space, "--reason", "Not now", "--json",
        ])
        .env("BROWSER", &opener)
        .output()
        .await
        .unwrap();
    assert_eq!(decline.status.code(), Some(5));
    assert_eq!(body(&decline)["needs_click"], true);
    assert!(
        body(&decline)["detail"]
            .as_str()
            .unwrap()
            .contains("took this answer back")
    );
    assert!(!marker.exists());
}

#[tokio::test]
async fn goal_set_derives_title_up_to_server_texts_title_limit() {
    let server = Server::signed_in_with(json!({"texts": {"title": 400}})).await;
    let space = create(&server, "Long titles").await;
    let outcome = format!("{}end", "word ".repeat(59));
    assert_eq!(outcome.chars().count(), 298);
    let output = server
        .run(&[
            "goal",
            "set",
            "--space",
            &space,
            "--outcome",
            &outcome,
            "--check",
            "Ready",
            "--due",
            "2027-01-15",
            "--json",
        ])
        .await;
    assert_success(&output);
    assert_eq!(body(&output)["title"], outcome);
}

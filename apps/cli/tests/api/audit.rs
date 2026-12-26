use std::process::Output;

use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep, timeout};

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_success, assert_usage, body, create, create_entry,
    create_task, list_items, next_command, run_list_hint,
};

const CSV_HEADER: &str = "event_id,occurred_at,kind,actor_kind,actor_person_id,actor_person_name,actor_person_former,actor_agent_id,actor_agent_name,actor_token_id,actor_token_name,target_kind,target_id,target_key,target_name,target_former,target_short_link,space_id,space_slug,space_name\r\n";

#[tokio::test]
async fn audit_list_reads_filters_exports_and_refuses() {
    let server = Server::signed_in_with(json!({"audit": true})).await;
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    seed_audit_world(&server).await;
    let deadline = Instant::now() + WAIT;
    let first = loop {
        let output = server.run(&["audit", "list", "--json"]).await;
        assert_success(&output);
        if list_items(&output)
            .iter()
            .any(|item| item["hidden"]["events"] == 3)
        {
            break output;
        }
        assert!(
            Instant::now() < deadline,
            "Audit indexing did not finish: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    };
    assert_audit_pages(&server, &first).await;
    assert_audit_filters(&server).await;
    assert_audit_csv(&server, &first).await;
    assert_audit_refusals(&server).await;
}

#[tokio::test]
async fn audit_list_marks_former_member() {
    let mut server = Server::signed_in_with(json!({"audit": true})).await;
    server.remove_second_user().await;
    let list = ["audit", "list", "--kind", "person.removed"];
    let deadline = Instant::now() + WAIT;
    let removed = loop {
        let output = server.run(&[list.as_slice(), &["--json"]].concat()).await;
        assert_success(&output);
        let item = list_items(&output).remove(0);
        if item.get("event_id").is_some() {
            break item;
        }
        assert!(Instant::now() < deadline, "Missing removal: {output:?}");
        sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(removed["target"]["former"], true);
    let text = server.run(&list).await;
    assert_success(&text);
    let former = format!("{SECOND_USERNAME}, former member");
    assert!(String::from_utf8_lossy(&text.stdout).contains(&former));
    let csv = server.run(&[list.as_slice(), &["--csv"]].concat()).await;
    assert_success(&csv);
    let csv = String::from_utf8(csv.stdout).unwrap();
    let row: Vec<&str> = csv.lines().nth(1).unwrap().split(',').collect();
    assert_eq!(row[6], "", "{csv}");
    assert_eq!(row[15], "true", "{csv}");
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires valid fixture responses."
)]
async fn seed_audit_world(server: &Server) {
    let space = create(server, "Audit visible").await;
    create_entry(server, &space, "Visible.md", "Visible entry", "Body").await;
    let agent = server.agent("Audit agent").await;
    create_task(server, &space, &agent, "Audited\u{1b}task").await;
    for index in 0..26 {
        let changed = server
            .run(&[
                "space",
                "change",
                &space,
                "--name",
                &format!("Audit visible {index}"),
            ])
            .await;
        assert_success(&changed);
    }
    let mut hidden_space = String::new();
    for name in ["Audit secret one", "Audit secret two"] {
        let output = server
            .run_as(SECOND_USERNAME, &["space", "create", name, "--json"])
            .await;
        assert_success(&output);
        hidden_space = body(&output)["slug"].as_str().unwrap().to_owned();
    }
    let output = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "write",
                "Secret.md",
                "--space",
                &hidden_space,
                "--summary",
                "Secret",
                "--content",
                "Secret",
            ],
        )
        .await;
    assert_success(&output);
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires valid audit output."
)]
async fn assert_audit_pages(server: &Server, first: &Output) {
    assert!(first.stderr.is_empty());
    let lines = list_items(first);
    assert_eq!(lines.len(), 26);
    assert_eq!(
        lines.last().unwrap(),
        &json!({"hidden":{"events":3,"private_spaces":2}})
    );
    let items = &lines[..25];
    assert!(
        items
            .windows(2)
            .all(|pair| pair[0]["occurred_at"].as_str() >= pair[1]["occurred_at"].as_str())
    );
    assert!(
        items
            .iter()
            .all(|item| item["occurred_at"].as_str().unwrap().ends_with('Z')
                && item.get("event_id").is_some())
    );
    let raw = String::from_utf8_lossy(&first.stdout);
    assert!(raw.lines().last().unwrap().starts_with("{\"next\":"));
    let next = next_command(first).unwrap();
    let last = run_list_hint(server, &next).await;
    assert_success(&last);
    assert!(last.stderr.is_empty());
    assert!(next_command(&last).is_none());
    assert!(
        list_items(&last)
            .iter()
            .all(|item| item.get("hidden").is_none())
    );
    let human = server.run(&["audit", "list"]).await;
    assert_success(&human);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.starts_with("Time\tActor\tKind\tTarget\tSpace\n"));
    let time_cell = text.lines().nth(1).unwrap().split('\t').next().unwrap();
    assert!(
        !time_cell.ends_with('Z')
            && !time_cell.contains('T')
            && (time_cell.ends_with(" AM") || time_cell.ends_with(" PM")),
        "{time_cell}"
    );
    assert!(text.ends_with("3 events in 2 private spaces\n"));
    assert!(!text.contains('@'));
    assert!(text.contains(&server.username));
    assert!(text.contains("space.changed") && text.contains("Audit visible 25"));
    let last = run_list_hint(server, &String::from_utf8_lossy(&human.stderr)).await;
    assert_success(&last);
    assert!(last.stderr.is_empty());
    let text = String::from_utf8_lossy(&last.stdout);
    assert!(!text.contains("private spaces"));
    assert!(text.contains(&format!("Audit agent ({})", server.username)));
    assert!(
        text.contains("Audited\\u{1b}task") && text.contains("T-1"),
        "{text}"
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires valid audit output."
)]
async fn assert_audit_filters(server: &Server) {
    let started = server
        .run(&["audit", "list", "--kind", "task.started", "--json"])
        .await;
    assert_success(&started);
    let lines = list_items(&started);
    assert_eq!(
        lines.last().unwrap(),
        &json!({"hidden":{"events":0,"private_spaces":0}})
    );
    let timestamp = lines[0]["occurred_at"].as_str().unwrap();
    let date = &timestamp[..10];
    let filtered = server
        .run(&[
            "audit",
            "list",
            "--person",
            &server.username,
            "--actor",
            "agents",
            "--kind",
            "task.started",
            "--kind",
            "knowledge.written",
            "--from",
            date,
            "--to",
            date,
            "--json",
        ])
        .await;
    assert_success(&filtered);
    assert_eq!(list_items(&filtered), lines);
    let filtered = server
        .run(&[
            "audit",
            "list",
            "--from",
            timestamp,
            "--to",
            timestamp,
            "--kind",
            "task.started",
            "--json",
        ])
        .await;
    assert_success(&filtered);
    assert_eq!(list_items(&filtered), lines);
    let second_person = server
        .run(&["audit", "list", "--person", SECOND_USERNAME, "--json"])
        .await;
    assert_success(&second_person);
    assert_eq!(
        list_items(&second_person),
        vec![json!({"hidden":{"events":3,"private_spaces":2}})]
    );
    assert_audit_filter_hint(server, date).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires a next-page command."
)]
async fn assert_audit_filter_hint(server: &Server, date: &str) {
    let filters = [
        "audit",
        "list",
        "--person",
        &server.username,
        "--actor",
        "people",
        "--kind",
        "space.changed",
        "--kind",
        "space.created",
        "--from",
        date,
        "--to",
        date,
        "--json",
    ];
    let output = server.run(&filters).await;
    assert_success(&output);
    let hint = next_command(&output).unwrap();
    for flag in [
        "--person",
        "--actor 'people'",
        "--kind 'space.changed'",
        "--kind 'space.created'",
        "--from",
        "T00:00:00.000Z",
        "--to",
        "T23:59:59.999Z",
    ] {
        assert!(hint.contains(flag), "{hint}");
    }
    assert!(
        list_items(&output)
            .iter()
            .filter(|item| item.get("event_id").is_some())
            .all(|item| item["actor"]["kind"] == "person")
    );
    let last = run_list_hint(server, &hint).await;
    assert_success(&last);
    let people_tasks = server
        .run(&[
            "audit",
            "list",
            "--kind",
            "task.started",
            "--actor",
            "people",
            "--json",
        ])
        .await;
    assert_success(&people_tasks);
    assert_eq!(
        list_items(&people_tasks),
        vec![json!({"hidden":{"events":0,"private_spaces":0}})]
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires valid audit output."
)]
async fn assert_audit_csv(server: &Server, first: &Output) {
    let positive = server
        .run(&["audit", "list", "--kind", "knowledge.written", "--csv"])
        .await;
    assert_success(&positive);
    let text = String::from_utf8_lossy(&positive.stdout);
    assert!(text.starts_with(CSV_HEADER));
    assert!(text.contains("Visible.md") && !text.contains("Secret"));
    assert_eq!(positive.stderr, b"1 event in 1 private space\n");
    let all = server.run(&["audit", "list", "--csv"]).await;
    assert_success(&all);
    assert!(all.stdout.starts_with(CSV_HEADER.as_bytes()));
    assert!(!all.stdout.contains(&0x1b));
    assert!(String::from_utf8_lossy(&all.stdout).contains("Audited\\u{1b}task"));
    let items = list_items(first);
    let hidden = &items.last().unwrap()["hidden"];
    assert_eq!(
        all.stderr,
        format!(
            "{} events in {} private spaces\n",
            hidden["events"], hidden["private_spaces"]
        )
        .as_bytes()
    );
    let zero = server
        .run(&["audit", "list", "--kind", "task.started", "--csv"])
        .await;
    assert_success(&zero);
    assert!(zero.stdout.starts_with(CSV_HEADER.as_bytes()));
    assert!(zero.stderr.is_empty());
    let deadline = Instant::now() + WAIT;
    loop {
        let output = server
            .run(&["audit", "list", "--kind", "audit_log.exported", "--json"])
            .await;
        assert_success(&output);
        if list_items(&output)
            .iter()
            .filter(|item| item["kind"] == "audit_log.exported")
            .count()
            == 3
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Missing export events: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires valid audit output."
)]
async fn assert_audit_refusals(server: &Server) {
    for csv in [false, true] {
        let args: &[&str] = if csv {
            &["audit", "list", "--csv"]
        } else {
            &["audit", "list", "--json"]
        };
        let refused = server.run_as(SECOND_USERNAME, args).await;
        assert_eq!(refused.status.code(), Some(1));
        assert!(refused.stdout.is_empty());
        if csv {
            assert_eq!(
                String::from_utf8_lossy(&refused.stderr),
                "Only organization admins can read the audit log.\n"
            );
        } else {
            let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
            assert_eq!(problem["code"], "access.role_not_allowed");
            assert_eq!(
                problem["detail"],
                "Only organization admins can read the audit log."
            );
        }
    }
    for (from, to) in [
        ("2026-12-02", "2026-12-01"),
        ("2026-12-02T00:00:00.000Z", "2026-12-01T23:59:59.999Z"),
    ] {
        let output = server
            .run(&["audit", "list", "--from", from, "--to", to, "--json"])
            .await;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap()["code"],
            "validation.failed"
        );
    }
    assert_usage(&server.run(&["audit", "list", "--csv", "--json"]).await);
    assert_usage(&server.run(&["--json", "audit", "list", "--csv"]).await);
    let output = server
        .run(&["audit", "list", "--csv", "--after", "tok"])
        .await;
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("error:"));
    let mut command = server.cli(&["audit", "list", "--csv"]);
    command.env("TMPDIR", server.directory.path().join("missing-tmp"));
    let spool_failed = timeout(WAIT, command.output()).await.unwrap().unwrap();
    assert_eq!(spool_failed.status.code(), Some(2));
    assert!(spool_failed.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&spool_failed.stderr)
            .starts_with("Could not spool the CSV response:")
    );
}

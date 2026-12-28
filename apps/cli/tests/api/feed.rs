use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, FixedOffset, TimeDelta};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};

use crate::agent_shell::find_agent_id;
use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, create, create_task,
    finish_attempts, human_time, list_items, next_command, run_in_home, run_list_hint, run_with_tz,
    save_agent_credentials, space_path, task_context, team,
};

#[tokio::test]
async fn feed_list_prints_cards_newest_first_across_spaces() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team work").await;
    let other = create(&server, "Annual plans").await;
    let agent = server.agent("Harbor").await;
    for space in [&space, &other] {
        let task = create_task(&server, space, &agent, "Launch report").await;
        finish_attempts(&server, space, &task, &[&agent]).await;
    }
    let cards = wait_for_cards(&server, &["--kind", "results"], 2).await;
    assert!(
        cards
            .windows(2)
            .all(|pair| pair[0]["newest_at"].as_str() >= pair[1]["newest_at"].as_str())
    );
    assert_success(&server.run(&["space", "use", &space]).await);
    let output = server.run(&["feed", "list"]).await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("What changed in Team, newest first\n"));
    let all = server.run(&["feed", "list", "--json"]).await;
    assert_success(&all);
    let api = server
        .json(
            Method::GET,
            "/v1/namespaces/team/feed?limit=20",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    assert_eq!(json!(list_items(&all)), api["items"]);
    let mut previous = 0;
    for card in list_items(&all) {
        let record = &card["record"];
        let name = card["space"]["name"].as_str().unwrap();
        let anchor = if record["kind"] == "space" {
            format!("{name} · outside any goal or task")
        } else {
            format!(
                "{} · {} · {} · {} · {name}",
                record["key"].as_str().unwrap(),
                record["title"].as_str().unwrap(),
                record["state"].as_str().unwrap(),
                record["short_link"].as_str().unwrap()
            )
        };
        let index = text.find(&anchor).unwrap();
        assert!(index > previous);
        previous = index;
        for line in card["lines"].as_array().unwrap() {
            assert!(text.contains(&format!(
                "  {} · {}\n",
                line["text"].as_str().unwrap(),
                human_time(&line["at"])
            )));
        }
        assert!(card.get("seen").is_none());
    }
    assert!(text.contains("Annual plans") && text.contains("outside any goal or task"));
    assert!(!text.contains("caught up") && !text.contains("seen"));
}

#[tokio::test]
async fn feed_list_filters_by_each_option() {
    let server = team().await;
    let space = create(&server, "Annual plans").await;
    assert_success(
        &server
            .run(&[
                "goal",
                "set",
                "--space",
                &space,
                "--outcome",
                "Launch partners",
                "--check",
                "Partners live",
                "--due",
                "2099-12-05",
            ])
            .await,
    );
    let agent = server.agent("Harbor").await;
    let other = server.agent("Quill").await;
    let task = server
        .json(
            Method::POST,
            &format!("{}/tasks", space_path(&space)),
            json!({"title":"Goal work", "goal":"G-1"}),
            agent["access_token"].as_str(),
        )
        .await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    let task = create_task(&server, &space, &other, "Other work").await;
    finish_attempts(&server, &space, &task, &[&other]).await;
    let base = ["--space", space.as_str(), "--kind", "results"];
    let cards = wait_for_cards(&server, &base, 2).await;
    let id = find_agent_id(&server, "Harbor").await;
    for filter in [["--goal", "G-1"], ["--agent", &id]] {
        let output = server
            .run(&[&["feed", "list"][..], &base, &filter, &["--json"]].concat())
            .await;
        assert_success(&output);
        let filtered = list_items(&output);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0]["record"]["key"], "G-1");
    }
    assert!(cards.iter().all(|card| {
        card["lines"]
            .as_array()
            .unwrap()
            .iter()
            .all(|line| line["kind"] == "task_ended")
    }));
    assert_goal_and_person_filters(&server, &space).await;
}

async fn assert_goal_and_person_filters(server: &Server, space: &str) {
    let people = server.run(&["person", "list", "--json"]).await;
    assert_success(&people);
    let person = list_items(&people)
        .into_iter()
        .find(|person| person["username"] == SECOND_USERNAME)
        .unwrap();
    let empty = server
        .run(&["feed", "list", "--person", person["id"].as_str().unwrap()])
        .await;
    assert_success(&empty);
    assert_eq!(empty.stdout, b"Nothing matches these options.\n");
    let goal = server
        .run(&["feed", "list", "--space", space, "--goal", "G-1"])
        .await;
    assert_success(&goal);
    let text = String::from_utf8(goal.stdout).unwrap();
    assert!(text.contains("G-1 · ") && !text.contains("Other work"));
}

#[tokio::test]
async fn feed_list_next_command_walks_cards_that_share_a_time() {
    let (server, space, agent) = task_context().await;
    let parent = create_task(&server, &space, &agent, "Launch program").await;
    for index in 0..22 {
        server
            .json(
                Method::POST,
                &format!("{}/tasks", space_path(&space)),
                json!({"title":format!("Launch step {index}"), "parent":parent["task_id"]}),
                agent["access_token"].as_str(),
            )
            .await;
    }
    server
        .json(
            Method::POST,
            &format!(
                "{}/tasks/{}/cancel",
                space_path(&space),
                parent["task_id"].as_str().unwrap()
            ),
            json!({"reason":{"code":"not_needed", "words":"Program canceled"}}),
            agent["access_token"].as_str(),
        )
        .await;
    let filters = [
        "--space",
        space.as_str(),
        "--kind",
        "results",
        "--kind",
        "answers",
        "--since",
        "2000-01-01T00:00:00+00:00",
    ];
    let first = wait_for_cards(&server, &filters, 20).await;
    assert!(
        first
            .iter()
            .all(|card| card["newest_at"] == first[0]["newest_at"])
    );
    assert_feed_pages(&server, &filters).await;
}

async fn assert_feed_pages(server: &Server, filters: &[&str]) {
    let mut json_ids = BTreeSet::new();
    for mode in ["human", "json"] {
        let arguments = [
            &["feed", "list"][..],
            filters,
            if mode == "json" { &["--json"][..] } else { &[] },
        ]
        .concat();
        let output = server.run(&arguments).await;
        assert_success(&output);
        let hint = if mode == "json" {
            assert!(output.stderr.is_empty());
            next_command(&output).unwrap()
        } else {
            assert!(String::from_utf8_lossy(&output.stdout).ends_with("20 of 23 shown.\n"));
            String::from_utf8(output.stderr.clone())
                .unwrap()
                .trim()
                .strip_prefix("Next page: ")
                .unwrap()
                .to_owned()
        };
        for part in [
            "lorebay feed list --space 'team/",
            "--kind 'results' --kind 'answers'",
            "--since '2000-01-01T00:00:00+00:00'",
            "--before ",
            "--before-card ",
        ] {
            assert!(hint.contains(part), "{hint}");
        }
        assert_eq!(hint.ends_with(" --json"), mode == "json");
        let last = run_list_hint(server, &hint).await;
        assert_success(&last);
        assert!(last.stderr.is_empty());
        assert!(next_command(&last).is_none());
        if mode == "json" {
            let cards = [list_items(&output), list_items(&last)].concat();
            assert_eq!(cards.len(), 23);
            json_ids.extend(
                cards
                    .into_iter()
                    .map(|card| card["id"].as_str().unwrap().to_owned()),
            );
        } else {
            let joined = [output.stdout, last.stdout].concat();
            let text = String::from_utf8(joined).unwrap();
            for key in 1..=23 {
                assert_eq!(text.matches(&format!("T-{key} · ")).count(), 1);
            }
        }
    }
    assert_eq!(json_ids.len(), 23);
}

#[tokio::test]
async fn feed_list_since_counts_a_date_in_the_device_zone() {
    let server = Server::signed_in().await;
    let space = create(&server, "Annual plans").await;
    for (scope, place) in [
        (vec![], "your spaces"),
        (vec!["--space", space.as_str()], "Annual plans"),
    ] {
        let output = server.run(&[&["feed", "list"][..], &scope].concat()).await;
        assert_success(&output);
        assert_eq!(
            output.stdout,
            format!("Nothing has happened in {place} yet.\n").as_bytes()
        );
    }
    let agent = server.agent("Harbor").await;
    let task = create_task(&server, &space, &agent, "Launch report").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    let cards = wait_for_cards(&server, &["--space", &space, "--kind", "results"], 1).await;
    assert_feed_since_dates(&server, &space, &cards[0]["newest_at"]).await;
}

async fn assert_feed_since_dates(server: &Server, space: &str, newest: &Value) {
    let at = DateTime::parse_from_rfc3339(newest.as_str().unwrap()).unwrap();
    let date = at
        .with_timezone(&FixedOffset::east_opt(14 * 3600).unwrap())
        .date_naive();
    let since = date.to_string();
    let output = run_with_tz(
        server,
        "Pacific/Kiritimati",
        &["feed", "list", "--space", space, "--since", &since],
    )
    .await;
    assert_success(&output);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with(&format!(
        "What changed in Annual plans since {}, newest first\n",
        date.format("%b %-d")
    )));
    assert!(text.contains("T-1 · "));
    let west = at.with_timezone(&FixedOffset::west_opt(12 * 3600).unwrap());
    let next = west.date_naive() + TimeDelta::days(1);
    let next_text = next.to_string();
    let label = next.format(if next.year() == west.year() {
        "%b %-d"
    } else {
        "%b %-d, %Y"
    });
    for (scope, place) in [
        (vec![], "your spaces"),
        (vec!["--space", space], "Annual plans"),
    ] {
        let args = [&["feed", "list", "--since", &next_text][..], &scope].concat();
        let output = run_with_tz(server, "Etc/GMT+12", &args).await;
        assert_success(&output);
        assert_eq!(
            output.stdout,
            format!("Nothing changed in {place} since {}.\n", label).as_bytes()
        );
    }
    let old = server
        .run(&["feed", "list", "--space", space, "--since", "2000-01-01"])
        .await;
    assert_success(&old);
    assert!(
        String::from_utf8_lossy(&old.stdout)
            .starts_with("What changed in Annual plans since Jan 1, 2000, newest first\n")
    );
}

#[tokio::test]
async fn feed_list_refusals_keep_their_codes() {
    let mut server = team().await;
    for (args, exit, code) in [
        (vec!["--goal", "G-1"], 2, "validation.failed"),
        (
            vec!["--before-card", "019b0200-0000-7000-8000-000000000016"],
            2,
            "validation.failed",
        ),
        (vec!["--kind", "unknown"], 2, "validation.failed"),
        (vec!["--space", "missing"], 4, "not_found.generic"),
        (vec!["--since", "2026-2-03"], 2, "cli.usage"),
        (vec!["--since", "2026-02-30"], 2, "cli.usage"),
    ] {
        assert_json_error(
            &server
                .run(&[&["feed", "list", "--json"][..], &args].concat())
                .await,
            exit,
            code,
        );
    }
    assert_feed_space_hidden(&server).await;
    let agent = server.agent("Harbor").await;
    let home = save_agent_credentials(&server, "feed-agent", &agent);
    let allowed = run_in_home(&server, &home, &["feed", "list", "--json"], None).await;
    assert_success(&allowed);
    assert_feed_surface_closed(&mut server).await;
}

async fn assert_feed_space_hidden(server: &Server) {
    let hidden = server
        .run_as(
            SECOND_USERNAME,
            &[
                "space",
                "create",
                "Payroll",
                "--visibility",
                "private",
                "--json",
            ],
        )
        .await;
    assert_success(&hidden);
    assert_json_error(
        &server
            .run(&[
                "feed",
                "list",
                "--space",
                body(&hidden)["slug"].as_str().unwrap(),
                "--json",
            ])
            .await,
        4,
        "not_found.generic",
    );
}

async fn assert_feed_surface_closed(server: &mut Server) {
    let mut credentials = server.credentials();
    credentials["surfaces"]
        .as_array_mut()
        .unwrap()
        .retain(|surface| surface != "feed");
    server.save_credentials(&credentials);
    server.stop();
    for scope in [vec![], vec!["--space", "team/payroll"]] {
        assert_json_error(
            &server
                .run(&[&["feed", "list", "--json"][..], &scope].concat())
                .await,
            7,
            "server.feature_unsupported",
        );
    }
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(
        !String::from_utf8_lossy(&help.stdout)
            .split_whitespace()
            .any(|word| word == "feed")
    );
}

#[tokio::test]
async fn feed_list_prints_returned_task_as_returned() {
    let server = Server::signed_in().await;
    let space = create(&server, "Team work").await;
    let agent = server.agent("Harbor").await;
    let task = create_task(&server, &space, &agent, "Launch report").await;
    finish_attempts(&server, &space, &task, &[&agent]).await;
    wait_for_cards(&server, &["--kind", "results"], 1).await;
    let key = task["key"].as_str().unwrap();
    let returned = server
        .run(&[
            "task",
            "return",
            key,
            "--version",
            "v1",
            "--reason",
            "Too short",
            "--space",
            &space,
        ])
        .await;
    assert_success(&returned);

    let output = server.run(&["feed", "list", "--space", &space]).await;

    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Launch report · returned · "), "{text}");
}

async fn wait_for_cards(server: &Server, options: &[&str], count: usize) -> Vec<Value> {
    let deadline = Instant::now() + WAIT;
    loop {
        let output = server
            .run(&[&["feed", "list", "--json"][..], options].concat())
            .await;
        assert_success(&output);
        let cards = list_items(&output);
        if cards.len() == count {
            return cards;
        }
        assert!(
            Instant::now() < deadline,
            "Feed indexing did not finish: {output:?}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

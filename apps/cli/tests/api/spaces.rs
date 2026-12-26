use crate::helpers::WAIT;
use crate::helpers::{create_task, done_body};
use std::ffi::OsStr;
use std::fs;
use std::iter::once;
use std::process::Output;
use tokio::time::timeout;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    SECOND_USERNAME, Server, ask_question_request, assert_json_error,
    assert_ok_destination_outside_bases, assert_removal, assert_removed, assert_space_member,
    assert_success, assert_task_error, assert_usage, body, create, list_items, output_args,
    space_path, team, terminal_answer,
};

#[tokio::test]
async fn member_add_lets_second_person_list_space() {
    let server = team().await;
    let space = create(&server, "Team").await;
    for mode in ["human", "json"] {
        let users = server.run(&output_args(mode, &["person", "list"])).await;
        assert_success(&users);
        if mode == "json" {
            let people = list_items(&users);
            assert_eq!(people.len(), 2);
            assert!(people.iter().all(|person| person["id"].as_str().is_some()));
            assert!(
                people
                    .iter()
                    .any(|person| person["username"] == SECOND_USERNAME)
            );
        } else {
            assert!(String::from_utf8_lossy(&users.stdout).contains(SECOND_USERNAME));
        }
    }
    assert_member_add_roles_reach_server(&server, &space).await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--joining-role", "viewer"])
            .await,
    );
    let added = server
        .run(&[
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_success(&added);
    assert_eq!(
        body(&added),
        json!({"outcome":"done","type":"human","username":SECOND_USERNAME,"name":SECOND_USERNAME,"role":"viewer","space_role_cap":null, "through_reach":false})
    );
    let shown = server.run(&["space", "show", &space, "--json"]).await;
    assert_success(&shown);
    assert_second_person_space_list(&server, &space, &shown).await;
}

async fn assert_second_person_space_list(server: &Server, space: &str, shown: &Output) {
    for mode in ["human", "json"] {
        let list = server
            .run_as(SECOND_USERNAME, &output_args(mode, &["space", "list"]))
            .await;
        assert_success(&list);
        assert!(list.stderr.is_empty());
        if mode == "json" {
            let mut items = list_items(&list);
            assert_eq!(items.len(), 1);
            let joined_at = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("joined_at"));
            assert!(
                joined_at.as_ref().is_some_and(|value| value.is_string()),
                "{joined_at:?}"
            );
            let mut expected = body(shown);
            expected["role"] = json!("viewer");
            expected["caller_person"] = json!(SECOND_USERNAME);
            assert_eq!(items, vec![expected]);
        } else {
            let heading = "Slug\tName\tAbout\tRole\tVisibility\tPeople\tAgents\tID";
            let shown_body = body(shown);
            let id = shown_body["id"].as_str().unwrap_or_default();
            let expected = format!("{heading}\n{space}\tTeam\t\tviewer\tOpen\t2\t0\t{id}\n");
            assert_eq!(String::from_utf8(list.stdout), Ok(expected));
        }
    }
}

#[tokio::test]
async fn space_rename_updates_name_and_about() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let qualified = format!("team/{space}");
    let changed = server
        .run(&[
            "space",
            "change",
            &qualified,
            "--name",
            "Renamed",
            "--about",
            "New about",
            "--visibility",
            "private",
            "--joining-role",
            "admin",
            "--adders",
            "contributors",
            "--json",
        ])
        .await;
    assert_success(&changed);
    let expected = done_body(&changed);
    assert!(expected["id"].as_str().is_some());
    assert_eq!(expected["slug"], space);
    assert_eq!(expected["name"], "Renamed");
    assert_eq!(expected["about"], "New about");
    assert_eq!(expected["visibility"], "private");
    assert_eq!(expected["settings"]["joining_role"], "admin");
    assert_eq!(expected["settings"]["adders"], "contributors");
    assert_eq!(expected["role"], "owner");
    assert_eq!(expected["caller_person"], server.username);
    for reference in [&space, &qualified] {
        let shown = server.run(&["space", "show", reference, "--json"]).await;
        assert_success(&shown);
        assert_eq!(body(&shown), expected);
    }
    let human = server.run(&["space", "show", &space]).await;
    assert_success(&human);
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        format!(
            "Slug: {space}\nName: Renamed\nAbout: New about\nRole: owner\nAgent approval required: false\nAgent role: contributor\nVisibility: Private\nJoining role: admin\nAdders: contributors\nID: {}\n",
            expected["id"].as_str().unwrap()
        )
    );
    assert_space_opened(&server, &space, &expected).await;
    for arguments in [vec!["--name", "Final"], vec!["--about", "Final about"]] {
        let mut command = vec!["space", "change", &space];
        command.extend(arguments);
        assert_success(&server.run(&command).await);
    }
    assert_success(&server.run(&["space", "change", &space, "--about="]).await);
    let final_space = server.run(&["space", "show", &space, "--json"]).await;
    assert_success(&final_space);
    assert_eq!(body(&final_space)["name"], "Final");
    assert_eq!(body(&final_space).get("about"), Some(&Value::Null));
    assert_eq!(body(&final_space)["id"], expected["id"]);
    assert_join_controls(&server, &space).await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One member lifecycle checks preview, refusal and confirmation through the CLI."
)]
async fn member_change_changes_role_in_member_list() {
    let server = team().await;
    let space = create(&server, "Team").await;
    for mode in ["human", "json"] {
        assert_success(
            &server
                .run(&output_args(
                    mode,
                    &[
                        "member",
                        "add",
                        SECOND_USERNAME,
                        "--space",
                        &space,
                        "--role",
                        "viewer",
                    ],
                ))
                .await,
        );
        for role in ["contributor", "admin", "owner"] {
            let changed = server
                .run(&output_args(
                    mode,
                    &[
                        "member",
                        "change",
                        SECOND_USERNAME,
                        "--space",
                        &space,
                        "--role",
                        role,
                    ],
                ))
                .await;
            assert_space_member(&changed, mode, role);
            let roster = server
                .run(&["member", "list", "--space", &space, "--json"])
                .await;
            assert_success(&roster);
            let items = list_items(&roster);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0]["person"]["username"], server.username);
            assert_eq!(items[0]["role"], "owner");
            assert_eq!(items[1]["person"]["username"], SECOND_USERNAME);
            assert_eq!(items[1]["role"], role);
        }
        let removed = server
            .run(&output_args(
                mode,
                &[
                    "member",
                    "remove",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--yes",
                ],
            ))
            .await;
        assert_removal(&removed, mode);
        assert_removed(&server, &space).await;
    }
}

async fn owned_goal(server: &Server, space: &str, title: &str) {
    let set = [
        "goal",
        "set",
        "--space",
        space,
        "--outcome",
        title,
        "--due",
        "2099-12-05",
        "--check",
        "Ready",
    ];
    assert_success(&server.run_as(SECOND_USERNAME, &set).await);
}

async fn add_goal_owner(server: &Server, space: &str) {
    let add = [
        "member",
        "add",
        SECOND_USERNAME,
        "--role",
        "contributor",
        "--space",
        space,
    ];
    assert_success(&server.run(&add).await);
    owned_goal(server, space, "Partner launch").await;
}

/// The second person owns two goals, one of them dropped, has a request waiting on them,
/// and their agent has work.
#[expect(
    clippy::unwrap_used,
    reason = "The setup requires the keys and person the server issued."
)]
async fn busy_member(server: &Server, space: &str) -> Vec<String> {
    add_goal_owner(server, space).await;
    owned_goal(server, space, "Old plan").await;
    let dropped = [
        "goal",
        "drop",
        "G-2",
        "--space",
        space,
        "--reason",
        "Not this year",
        "--yes",
    ];
    assert_success(&server.run_as(SECOND_USERNAME, &dropped).await);
    let agent = server.agent_as("Scribe", SECOND_USERNAME).await;
    let keeper = server.agent("Keeper").await;
    let base = space_path(space);
    let call = async |path: String, body: Value, caller: &Value| {
        let token = caller["access_token"].as_str();
        server.json(Method::POST, &path, body, token).await
    };
    call(format!("{base}/goals/G-1/pursue"), Value::Null, &agent).await;
    let started = create_task(server, space, &agent, "Draft the notes").await;
    let parent = create_task(server, space, &keeper, "Launch").await;
    let planned = json!({"title":"Check the links", "parent":parent["task_id"]});
    let claimed = call(format!("{base}/tasks"), planned, &keeper).await;
    let claim = format!(
        "{base}/tasks/{}/claim",
        claimed["task_id"].as_str().unwrap()
    );
    call(claim, Value::Null, &agent).await;
    let withdrawn = ask_question_request(server, space, &agent).await;
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let people = list_items(&listed);
    let second = people.iter().find(|row| row["username"] == SECOND_USERNAME);
    let question = json!({"to":second.unwrap()["id"], "question":"Ship it?"});
    let waiting = call(format!("{base}/requests/ask"), question, &keeper).await;
    [
        format!("task show {}", started["key"].as_str().unwrap()),
        format!("task show {}", claimed["key"].as_str().unwrap()),
        "goal show G-1".to_owned(),
        "goal show G-2".to_owned(),
        format!("request show {}", withdrawn["key"].as_str().unwrap()),
        format!("request show {}", waiting["key"].as_str().unwrap()),
    ]
    .into()
}

async fn busy_member_state(server: &Server, space: &str, reads: &[String]) -> Vec<Value> {
    let mut state = Vec::new();
    for read in reads {
        let mut arguments: Vec<_> = read.split(' ').collect();
        arguments.extend(["--space", space, "--json"]);
        let shown = server.run(&arguments).await;
        assert_success(&shown);
        state.push(body(&shown));
    }
    let roster = server
        .run(&["member", "list", "--space", space, "--json"])
        .await;
    assert_success(&roster);
    state.extend(list_items(&roster));
    state
}

fn assert_viewer_list(stderr: &str, username: &str) {
    for line in [
        format!("Goal G-1 Partner launch passes to {username} (@{username})."),
        format!("Goal G-2 Old plan passes to {username} (@{username})."),
        "Agent Scribe: 1 goals released, 1 tasks canceled, 1 planned tasks returned, 1 requests withdrawn."
            .to_owned(),
        format!("1 open request(s) pass to {username} (@{username})."),
    ] {
        assert!(stderr.contains(&line), "{line}: {stderr}");
    }
    assert!(!stderr.contains("leaves"), "{stderr}");
}

#[tokio::test]
async fn member_change_to_viewer_lists_and_asks() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let reads = busy_member(&server, &space).await;
    let args = [
        "member",
        "change",
        SECOND_USERNAME,
        "--space",
        &space,
        "--role",
        "viewer",
    ];
    let before = busy_member_state(&server, &space, &reads).await;
    let refused = terminal_answer(&server, &args, b"n\n").await;
    assert_eq!(busy_member_state(&server, &space, &reads).await, before);
    assert_eq!(refused.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_viewer_list(&stderr, &server.username);
    let question = format!("Make {SECOND_USERNAME} a Viewer of {space}? [y/N]");
    assert!(stderr.contains(&question), "{stderr}");
    let changed = terminal_answer(&server, &args, b"y\n").await;
    assert_success(&changed);
    assert_viewer_list(&String::from_utf8_lossy(&changed.stderr), &server.username);
    let after = busy_member_state(&server, &space, &reads).await;
    assert_eq!(after[0]["state"], "canceled");
    assert_eq!(after[1]["state"], "planned");
    for goal in &after[2..4] {
        assert_eq!(goal["owner"]["name"], server.username);
    }
    assert_eq!(after[2]["pursuer"], Value::Null);
    assert_eq!(after[4]["status"], "withdrawn");
    assert_eq!(after[5]["waits_on"]["name"], server.username);
    let member = after
        .iter()
        .find(|row| row["person"]["username"] == SECOND_USERNAME);
    assert_eq!(member.unwrap()["role"], "viewer");
}

#[tokio::test]
async fn member_change_to_viewer_needs_yes_without_terminal() {
    let server = team().await;
    let space = create(&server, "Team").await;
    add_goal_owner(&server, &space).await;
    let args = [
        "member",
        "change",
        SECOND_USERNAME,
        "--space",
        &space,
        "--role",
        "viewer",
    ];
    let refused = server.run(&args).await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("This needs confirming. Run it again with --yes."),
        "{stderr}"
    );
    let reads = ["goal show G-1".to_owned()];
    let state = busy_member_state(&server, &space, &reads).await;
    assert_eq!(state[0]["owner"]["name"], SECOND_USERNAME);
    let member = state
        .iter()
        .find(|row| row["person"]["username"] == SECOND_USERNAME);
    assert_eq!(member.unwrap()["role"], "contributor");
    let yes = [args.as_slice(), &["--yes"]].concat();
    let changed = server.run(&yes).await;
    assert_success(&changed);
    assert!(String::from_utf8_lossy(&changed.stdout).ends_with("\tviewer\n"));
    let stderr = String::from_utf8_lossy(&changed.stderr);
    let line = format!(
        "Goal G-1 Partner launch passes to {name} (@{name}).",
        name = server.username
    );
    assert!(stderr.contains(&line), "{stderr}");
    assert!(!stderr.contains("[y/N]"), "{stderr}");
    assert_space_member(&server.run(&args).await, "human", "viewer");
}

#[tokio::test]
async fn member_remove_names_owned_goals() {
    let server = team().await;
    let space = create(&server, "Team").await;
    add_goal_owner(&server, &space).await;
    let remove = [
        "member",
        "remove",
        SECOND_USERNAME,
        "--space",
        &space,
        "--yes",
    ];
    let removed = server.run(&remove).await;
    assert_success(&removed);
    let stderr = String::from_utf8_lossy(&removed.stderr);
    let line = format!(
        "Goal G-1 Partner launch passes to {name} (@{name}).",
        name = server.username
    );
    assert!(stderr.contains(&line), "{stderr}");
}

#[tokio::test]
async fn member_change_updates_named_agent_with_sponsor() {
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
    server.agent("Moss").await;
    server.agent_as("Moss", SECOND_USERNAME).await;

    let command = [
        "member",
        "change",
        "Moss",
        "--sponsor",
        SECOND_USERNAME,
        "--space",
        &space,
        "--role",
    ];
    for mode in ["human", "json"] {
        let args = [command.as_slice(), &["viewer"]].concat();
        let changed = server.run(&output_args(mode, &args)).await;
        assert_agent_role_output(&changed, mode);
    }
    let roster = server
        .run(&["member", "list", "--space", &space, "--json"])
        .await;
    assert_success(&roster);
    let items = list_items(&roster);
    assert_eq!(items.len(), 2);
    for (username, role) in [
        (server.username.as_str(), "contributor"),
        (SECOND_USERNAME, "viewer"),
    ] {
        let sponsor = items
            .iter()
            .find(|item| item["person"]["username"] == username)
            .unwrap();
        assert_eq!(sponsor["agents"][0]["agent"]["name"], "Moss");
        assert_eq!(sponsor["agents"][0]["role"], role);
    }

    let invalid = [command.as_slice(), &["admin"]].concat();
    let refused = server.run(&output_args("json", &invalid)).await;
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("validation.failed"));
}

fn assert_agent_role_output(changed: &Output, mode: &str) {
    assert_success(changed);
    if mode == "json" {
        let member = body(changed);
        assert_eq!(member["type"], "agent");
        assert_eq!(member["username"], SECOND_USERNAME);
        assert_eq!(member["agent_name"], "Moss");
        assert_eq!(member["role"], "viewer");
    } else {
        assert_eq!(
            String::from_utf8_lossy(&changed.stdout),
            format!("Type\tUsername\tAgent name\tRole\nagent\t{SECOND_USERNAME}\tMoss\tviewer\n"),
        );
    }
}

#[tokio::test]
async fn space_create_takes_slug_for_name_without_latin_letters() {
    let server = team().await;
    assert_success(
        &server
            .run(&["space", "create", "团队", "--slug", "research"])
            .await,
    );
    let shown = server.run(&["space", "show", "research", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["name"], "团队");
}

#[tokio::test]
async fn space_create_names_free_slug_when_name_has_no_latin_letters() {
    let server = team().await;
    let refused = server
        .run(&[
            "space",
            "create",
            "\u{5E74}\u{5EA6}\u{8BA1}\u{5212}",
            "--json",
        ])
        .await;
    let error = assert_json_error(&refused, 2, "validation.failed");
    let detail = error["detail"].as_str().unwrap_or_default();
    assert!(detail.ends_with("Add --slug space."), "{detail}");

    let named = [
        "space",
        "create",
        "\u{5E74}\u{5EA6}\u{8BA1}\u{5212}",
        "--slug",
        "space",
    ];
    assert_success(&server.run(&named).await);

    let next = server
        .run(&["space", "create", "\u{5B63}\u{5EA6}\u{8BA1}\u{5212}"])
        .await;
    assert_eq!(next.status.code(), Some(2));
    let printed = String::from_utf8_lossy(&next.stderr);
    assert!(printed.contains("Add --slug space-2."), "{printed}");
}

#[tokio::test]
async fn member_add_refuses_other_role_for_member() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let add = async |role: &str| {
        let arguments = [
            "member",
            "add",
            SECOND_USERNAME,
            "--space",
            &space,
            "--role",
            role,
            "--json",
        ];
        server.run(&arguments).await
    };
    assert_success(&add("contributor").await);
    assert_json_error(&add("viewer").await, 1, "cli.already_member");
    let roster = server
        .run(&["member", "list", "--space", &space, "--json"])
        .await;
    assert_eq!(list_items(&roster)[1]["role"], "contributor");
}

#[tokio::test]
async fn member_add_fails_with_server_error_when_caller_is_contributor() {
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
    let before = server
        .run(&["member", "list", "--space", &space, "--json"])
        .await;
    assert_success(&before);
    for mode in ["human", "json"] {
        let refused = server
            .run_as(
                SECOND_USERNAME,
                &output_args(
                    mode,
                    &[
                        "member",
                        "add",
                        &server.username,
                        "--space",
                        &space,
                        "--role",
                        "viewer",
                    ],
                ),
            )
            .await;
        assert_member_refusal(&refused, mode);
    }
    let roster = server
        .run(&["member", "list", "--space", &space, "--json"])
        .await;
    assert_success(&roster);
    assert_eq!(roster.stdout, before.stdout);
}

#[tokio::test]
async fn space_output_escapes_terminal_controls() {
    let server = team().await;
    let name = "Team\u{1b}[31m\n\t\r\u{7}";
    let about = "Line one\nLine two\tTab\u{1b}[0m\r";
    let created = server.run(&["space", "create", name]).await;
    assert_success(&created);
    let human = String::from_utf8(created.stdout).unwrap();
    assert!(human.contains("Name: Team\\u{1b}[31m\\n\\t\\r\\u{7}"));
    let changed = server
        .run(&["space", "change", "team-31m", "--about", about])
        .await;
    assert_success(&changed);
    let human = String::from_utf8(changed.stdout).unwrap();
    assert!(human.contains("About: Line one\\nLine two\\tTab\\u{1b}[0m\\r"));
    let list = server.run(&["space", "list"]).await;
    assert_success(&list);
    let list = String::from_utf8(list.stdout).unwrap();
    assert_eq!(list.lines().count(), 2);
    assert!(list.contains("Line one\\nLine two\\tTab\\u{1b}[0m\\r"));
    let shown = server.run(&["space", "show", "team-31m", "--json"]).await;
    assert_success(&shown);
    assert_eq!(body(&shown)["name"], name);
    assert_eq!(body(&shown)["about"], about);
}

#[tokio::test]
async fn commands_reject_invalid_arguments_before_calling_server() {
    let mut server = team().await;
    let space = create(&server, "Team").await;
    server.stop();
    for role in ["vewer"] {
        assert_usage(
            &server
                .run(&[
                    "member",
                    "add",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--role",
                    role,
                    "--json",
                ])
                .await,
        );
    }
    for role in ["vewer"] {
        assert_usage(
            &server
                .run(&[
                    "member",
                    "change",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--role",
                    role,
                    "--json",
                ])
                .await,
        );
    }
    for arguments in [
        vec!["space", "change", &space],
        vec!["space", "create"],
        vec!["space", "create", "Team", "--visibility", "Public"],
        vec!["space", "change", &space, "--joining-role", "owner"],
        vec!["task", "show", "T-1"],
        vec!["task", "show", "#T-1"],
        vec!["task", "show", "019b9c68-350a-7000-8000-000000000001"],
    ] {
        assert_usage(&server.run(&output_args("json", &arguments)).await);
    }
    for arguments in [
        vec!["space", "--help"],
        vec!["member", "change", "--help"],
        vec!["person", "list", "--help"],
    ] {
        assert_success(&server.run(&arguments).await);
    }
}

#[tokio::test]
async fn commands_preserve_server_validation_and_hidden_space_errors() {
    let server = team().await;
    let created = server
        .run(&[
            "space",
            "create",
            "Team",
            "--visibility",
            "private",
            "--json",
        ])
        .await;
    assert_success(&created);
    let created = done_body(&created);
    assert_eq!(created["visibility"], "private");
    let space = created["slug"].as_str().unwrap();
    for mode in ["human", "json"] {
        for arguments in [
            vec!["space", "create", ""],
            vec!["space", "list", "--after", "invalid"],
            vec!["person", "list", "--after", "invalid"],
            vec!["member", "list", "--space", space, "--after", "invalid"],
        ] {
            assert_task_error(
                &server.run(&output_args(mode, &arguments)).await,
                mode,
                "validation.failed",
            );
        }
        let hidden = server
            .run_as(
                SECOND_USERNAME,
                &output_args(mode, &["space", "show", space]),
            )
            .await;
        assert_task_error(&hidden, mode, "not_found.generic");
    }
    assert_usage(
        &server
            .run(&["space", "list", "--page-size", "0", "--json"])
            .await,
    );
    assert_outsider_open_and_join(&server).await;
}

async fn assert_outsider_open_and_join(server: &Server) {
    let slug = create(server, "Open plans").await;
    let address = format!("{}/team/{slug}", server.url);
    let record = server.run(&["space", "show", &slug, "--json"]).await;
    assert_success(&record);
    let record = body(&record);
    #[expect(
        clippy::unwrap_used,
        reason = "The open scenario requires the issued link."
    )]
    let short = record["short_link"].as_str().unwrap();
    for link in [&address, short] {
        let opened = server
            .run_as(SECOND_USERNAME, &["open", link, "--json"])
            .await;
        assert_success(&opened);
        assert_eq!(body(&opened)["joinable"], true);
        let shown = server.run_as(SECOND_USERNAME, &["open", link]).await;
        assert_success(&shown);
        assert!(
            String::from_utf8_lossy(&shown.stdout).contains("lorebay space join 'team/open-plans'")
        );
    }
    for link in [
        format!("{address}/feed"),
        format!("{address}/files"),
        format!("{address}/files/F-1?v=2"),
        format!("{address}/goals"),
        format!("{address}/knowledge"),
        format!("{address}/members"),
        format!("{address}/settings"),
        format!("{address}/tasks"),
        format!("{address}/goals/G-1/history"),
        format!("{address}?request=R-1"),
        format!("{short}?request=R-1"),
    ] {
        let hidden = server
            .run_as(SECOND_USERNAME, &["open", &link, "--json"])
            .await;
        assert_task_error(&hidden, "json", "not_found.generic");
    }
    assert_outsider_context(server, &slug).await;
}

async fn assert_outsider_context(server: &Server, slug: &str) {
    let revision = uuid::Uuid::now_v7().to_string();
    let context = [
        "context",
        "set",
        "--space",
        slug,
        "--revision",
        &revision,
        "--text",
        "Private notes",
        "--json",
    ];
    let cold = server.run_as(SECOND_USERNAME, &context).await;
    assert_task_error(&cold, "json", "not_found.generic");
    let joined = server
        .run_as(SECOND_USERNAME, &["space", "join", slug, "--json"])
        .await;
    assert_success(&joined);
    assert_eq!(body(&joined)["role"], "contributor");
    assert_success(
        &server
            .run_as(SECOND_USERNAME, &["space", "show", slug, "--json"])
            .await,
    );
    assert_success(
        &server
            .run(&[
                "member",
                "remove",
                SECOND_USERNAME,
                "--space",
                slug,
                "--yes",
                "--json",
            ])
            .await,
    );
    let warm = server.run_as(SECOND_USERNAME, &context).await;
    assert_task_error(&warm, "json", "not_found.generic");
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario validates the complete refusal."
)]
fn assert_member_refusal(refused: &Output, mode: &str) {
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    if mode == "json" {
        let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(error["status"], 403);
        assert_eq!(error["code"], "access.role_not_allowed");
        assert_eq!(error["exit_code"], 1);
        assert!(
            error["detail"]
                .as_str()
                .is_some_and(|detail| !detail.is_empty())
        );
    } else {
        assert!(
            String::from_utf8_lossy(&refused.stderr)
                .starts_with("The space role does not allow this operation")
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the successful join-prompt response"
)]
async fn assert_join_controls(server: &Server, space: &str) {
    let missing = server.run(&["space", "join-prompt", space, "--json"]).await;
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("validation.failed"));
    assert_prompt_in_terminal(server, space).await;
    let prompt = server
        .run(&["space", "join-prompt", space, "--tool", "codex", "--json"])
        .await;
    assert_success(&prompt);
    assert!(
        body(&prompt)["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("join_space"))
    );
    assert_join_connect_steps(server, space, &prompt).await;
    let plain = server
        .run(&[
            "space",
            "join-prompt",
            space,
            "--tool",
            "codex",
            "--prompt-only",
        ])
        .await;
    assert_success(&plain);
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout).trim(),
        body(&prompt)["prompt"].as_str().unwrap()
    );
    assert!(plain.stdout.len() < 1000);
    let rotated = server
        .run(&["space", "rotate-join-code", space, "--json"])
        .await;
    assert_success(&rotated);
    assert_ne!(body(&rotated)["join_code"], body(&prompt)["join_code"]);
    let current = server
        .run(&["space", "join-prompt", space, "--tool", "other", "--json"])
        .await;
    assert_success(&current);
    assert_eq!(body(&current)["join_code"], body(&rotated)["join_code"]);
    let changed = server
        .run(&["space", "change", space, "--agent-ok", "true", "--json"])
        .await;
    assert_success(&changed);
    assert_pending_decline(server, space).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the ID from the successful agent list"
)]
async fn assert_pending_decline(server: &Server, space: &str) {
    server.agent("Pending decline").await;
    let agents = server.run(&["agent", "list", "--json"]).await;
    assert_success(&agents);
    let pending = list_items(&agents)
        .into_iter()
        .find(|agent| agent["name"] == "Pending decline")
        .unwrap();
    let id = pending["id"].as_str().unwrap();
    let command = ["agent", "decline", id, "--space", space, "--json"];
    let declined = server.run(&command).await;
    assert_success(&declined);
    let declined = body(&declined);
    assert_eq!(declined["outcome"], "done");
    assert_eq!(declined["agent"]["name"], "Pending decline");
    let stale = server.run(&command).await;
    assert_eq!(stale.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stale.stderr).contains("agent.not_waiting"));
}

#[tokio::test]
async fn agent_ok_hands_off_without_wait_and_refuses_multi_space_or_non_lead() {
    let server = team().await;
    let space = create(&server, "Agent ok").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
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
    let (agent_id, _, req_id) = server.pending_agent_join(&space, "Pending ok").await;
    let team_id = body(&server.run(&["namespace", "show", "team", "--json"]).await)["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inbox = format!("{}/inbox?namespace={team_id}", server.url);
    assert_agent_ok_no_wait(&server, &space, "Pending ok", &req_id, &inbox).await;
    let non_lead = server
        .run_as(
            SECOND_USERNAME,
            &["agent", "ok", "Pending ok", "--space", &space, "--json"],
        )
        .await;
    assert_eq!(non_lead.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&non_lead.stderr).contains("access.role_not_allowed"));
    server.web_decide_agent(&agent_id, &space, "ok").await;
    let admitted = server
        .run(&["agent", "ok", "Pending ok", "--space", &space, "--json"])
        .await;
    assert_success(&admitted);
    assert_eq!(body(&admitted)["outcome"], "done");
    assert_eq!(body(&admitted)["agent"]["spaces"][0]["slug"], space);
    let second = create(&server, "Second ok").await;
    assert_success(
        &server
            .run(&["space", "change", &second, "--agent-ok", "true"])
            .await,
    );
    server.agent("Multi ok").await;
    let multi = server.run(&["agent", "ok", "Multi ok"]).await;
    assert_eq!(multi.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&multi.stderr).contains("Add --space <slug>."));
    assert_ok_destination_outside_bases(&server).await;
}

async fn assert_agent_ok_no_wait(
    server: &Server,
    space: &str,
    name: &str,
    req_id: &str,
    inbox: &str,
) {
    let human = server
        .run(&["agent", "ok", name, "--space", space, "--no-wait"])
        .await;
    assert_eq!(human.status.code(), Some(5));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(
        stderr.contains("a lead confirms in the browser. Open:"),
        "{stderr}"
    );
    assert!(stderr.contains(inbox), "{stderr}");
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(stdout.contains("Waiting on:"), "{stdout}");
    assert!(
        stdout.contains(&format!("Destination: {inbox}")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("Request ID: {req_id}")),
        "{stdout}"
    );
    let json_out = server
        .run(&["agent", "ok", name, "--space", space, "--no-wait", "--json"])
        .await;
    assert_eq!(json_out.status.code(), Some(5));
    assert_eq!(body(&json_out)["outcome"], "waiting");
    assert_eq!(body(&json_out)["destination"], inbox);
    assert_eq!(body(&json_out)["request_id"], req_id);
    let shown = server
        .run(&["request", "show", req_id, "--space", space, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["status"], "pending");
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn agent_ok_opens_inbox_and_polls_until_web_decision() {
    let server = team().await;
    let space = create(&server, "Browser ok").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (opener, marker) = server.browser_opener();
    let team_id = body(&server.run(&["namespace", "show", "team", "--json"]).await)["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inbox = format!("{}/inbox?namespace={team_id}", server.url);
    for (name, decision, expected_verb) in [
        ("Web approve", "ok", "approved"),
        ("Web decline", "decline", "declined"),
    ] {
        let _ = fs::remove_file(&marker);
        let (agent_id, key, _) = server.pending_agent_join(&space, name).await;
        let child = server
            .cli(&["agent", "ok", name, "--space", &space])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        assert_eq!(server.wait_for_browser_url(&marker).await, inbox);
        server.web_decide_agent(&agent_id, &space, decision).await;
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("{key} {expected_verb} by "))
                && stdout.contains(" · on the web · "),
            "{stdout}"
        );
    }
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn agent_ok_exits_five_when_no_browser_is_available() {
    let server = team().await;
    let space = create(&server, "No browser ok").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    let (_, _, req_id) = server.pending_agent_join(&space, "No browser").await;
    let output = server
        .run(&["agent", "ok", "No browser", "--space", &space])
        .await;
    assert_eq!(output.status.code(), Some(5));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("Request ID: {req_id}")),
        "{stdout}"
    );
    let shown = server
        .run(&["request", "show", &req_id, "--space", &space, "--json"])
        .await;
    assert_success(&shown);
    assert_eq!(body(&shown)["status"], "pending");
}

async fn assert_join_connect_steps(server: &Server, space: &str, codex_prompt: &Output) {
    assert!(
        body(codex_prompt)["connect_step"]
            .as_str()
            .is_some_and(|step| step.contains("codex mcp add lorebay --url '"))
    );
    let claude = server
        .run(&[
            "space",
            "join-prompt",
            space,
            "--tool",
            "claude-code",
            "--json",
        ])
        .await;
    assert_success(&claude);
    assert!(
        body(&claude)["connect_message"]
            .as_str()
            .is_some_and(|message| {
                message.contains("claude mcp add --transport http --scope user lorebay-")
            })
    );
    let antigravity = server
        .run(&["space", "join-prompt", space, "--tool", "antigravity"])
        .await;
    assert_success(&antigravity);
    let stdout = String::from_utf8_lossy(&antigravity.stdout);
    let message = stdout.find("First run \"agy mcp list\".");
    let step = stdout.find("Run it in a terminal:");
    assert!(message.is_some() && message < step, "{stdout}");
    let cursor = server
        .run(&["space", "join-prompt", space, "--tool", "cursor"])
        .await;
    assert_success(&cursor);
    let stdout = String::from_utf8_lossy(&cursor.stdout);
    assert!(stdout.contains("join_space"), "{stdout}");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts PTY setup, interaction and process output"
)]
async fn assert_prompt_in_terminal(server: &Server, space: &str) {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;
    let cli = server.cli(&["space", "join-prompt", space]);
    let cli = cli.as_std();
    let quote = |value: &OsStr| format!("'{}'", value.to_str().unwrap().replace('\'', "'\\''"));
    let command = once(cli.get_program())
        .chain(cli.get_args())
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ");
    let mut child = Command::new("/usr/bin/script")
        .args(["-qefc", &command, "/dev/null"])
        .env_clear()
        .envs(
            cli.get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .current_dir(server.directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"3\n").await.unwrap();
    let output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Which tool?"), "{text}");
    let message = text.find("Please connect Codex to Lorebay").unwrap();
    let steps = text.find("Run it in a terminal").unwrap();
    assert!(message < steps, "{text}");
    assert!(!text.contains("Prompt"), "{text}");
    let omitted = server.run(&["space", "join-prompt", space, "--json"]).await;
    assert_success(&omitted);
    let omitted = body(&omitted);
    assert_eq!(omitted["last_named_tool"], "codex", "{omitted}");
    assert!(
        omitted["connect_step"]
            .as_str()
            .is_some_and(|step| step.contains("codex mcp add")),
        "{omitted}"
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "The scenario opens the space's issued link."
)]
async fn assert_space_opened(server: &Server, space: &str, expected: &Value) {
    let address = format!("{}/team/{space}", server.url);
    let section = format!("{address}/tasks");
    for link in [&address, &section] {
        let opened = server.run(&["open", link, "--json"]).await;
        assert_success(&opened);
        assert_eq!(body(&opened), *expected);
    }
    let shown = server.run(&["space", "show", space]).await;
    let opened = server.run(&["open", &address]).await;
    assert_success(&opened);
    assert_eq!(opened.stdout, shown.stdout);
    let short = server
        .run(&["open", expected["short_link"].as_str().unwrap()])
        .await;
    assert_success(&short);
    assert_eq!(short.stdout, opened.stdout);
}

async fn assert_member_add_roles_reach_server(server: &Server, space: &str) {
    for role in ["admin", "owner"] {
        let added = server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                role,
                "--json",
            ])
            .await;
        assert_space_member(&added, "json", role);
        let roster = server
            .run(&["member", "list", "--space", space, "--json"])
            .await;
        assert_success(&roster);
        assert!(
            list_items(&roster)
                .iter()
                .any(|row| row["person"]["username"] == SECOND_USERNAME && row["role"] == role)
        );
        let removed = server
            .run(&[
                "member",
                "remove",
                "--yes",
                SECOND_USERNAME,
                "--space",
                space,
                "--json",
            ])
            .await;
        assert_removal(&removed, "json");
        assert_removed(server, space).await;
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One member lifecycle checks preview, refusal and confirmation through the CLI."
)]
async fn member_remove_previews_and_confirms() {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let server = team().await;
    let space = create(&server, "Removal preview").await;
    for mode in ["human", "json"] {
        let added = server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "contributor",
            ])
            .await;
        assert_success(&added);
        let agent = server
            .agent_as(&format!("Removal {mode}"), SECOND_USERNAME)
            .await;
        let task = create_task(&server, &space, &agent, "Removal work").await;

        let args = output_args(
            mode,
            &["member", "remove", SECOND_USERNAME, "--space", &space],
        );
        for answer in [
            None,
            Some(b"yes\n".as_slice()),
            Some(b"n\n".as_slice()),
            Some(b"\n".as_slice()),
        ] {
            let output = match answer {
                None => server.run(&args).await,
                Some(b"yes\n") => {
                    let mut child = server.cli(&args).stdin(Stdio::piped()).spawn().unwrap();
                    child
                        .stdin
                        .take()
                        .unwrap()
                        .write_all(b"yes\n")
                        .await
                        .unwrap();
                    child.wait_with_output().await.unwrap()
                }
                Some(answer) => terminal_answer(&server, &args, answer).await,
            };
            assert_removal_refusal(&output, mode, matches!(answer, Some(b"n\n" | b"\n")));
            let shown = server
                .run(&[
                    "task",
                    "show",
                    task["key"].as_str().unwrap(),
                    "--space",
                    &space,
                    "--json",
                ])
                .await;
            assert_success(&shown);
            assert_eq!(body(&shown)["state"], "working");
            let roster = server
                .run(&["member", "list", "--space", &space, "--json"])
                .await;
            assert!(
                list_items(&roster)
                    .iter()
                    .any(|row| row["person"]["username"] == SECOND_USERNAME)
            );
        }
        for answer in [b"y\n".as_slice(), b"yes\n".as_slice()] {
            let removed = terminal_answer(&server, &args, answer).await;
            assert_pty_removal(&removed, mode, answer == b"y\n");
            assert_removed(&server, &space).await;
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
        }
        let removed = server
            .run(&output_args(
                mode,
                &[
                    "member",
                    "remove",
                    SECOND_USERNAME,
                    "--space",
                    &space,
                    "--yes",
                ],
            ))
            .await;
        assert_removal(&removed, mode);
        assert_removed(&server, &space).await;
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario parses CLI JSON stderr lines and asserts preview entries"
)]
fn assert_removal_refusal(output: &Output, mode: &str, pty: bool) {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    if mode != "json" {
        assert_human_removal_preview(&stderr, true);
        if pty {
            assert!(stderr.contains("[y/N]"), "{stderr}");
        }
        assert!(
            stderr.contains("This needs confirming. Run it again with --yes."),
            "{stderr}"
        );
        return;
    }
    let lines: Vec<&str> = stderr.lines().collect();
    if !pty {
        assert_eq!(lines.len(), 1, "{stderr}");
        let error: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(error["code"], "cli.cancelled");
        assert_eq!(error["exit_code"], 2);
        assert_eq!(error["preview"].as_array().unwrap().len(), 3);
        return;
    }
    assert_eq!(lines.len(), 3, "{stderr}");
    let preview: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(preview["preview"].as_array().unwrap().len(), 3);
    assert_eq!(preview["preview"][2]["kind"], "agent");
    assert!(lines[1].contains("[y/N]"), "{stderr}");
    let error: Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(error["code"], "cli.cancelled");
    assert_eq!(error["exit_code"], 2);
    assert_eq!(error["preview"].as_array().unwrap().len(), 3);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario parses CLI JSON stderr preview lines"
)]
fn assert_pty_removal(removed: &Output, mode: &str, with_agent: bool) {
    assert_success(removed);
    let stderr = String::from_utf8_lossy(&removed.stderr);
    if mode != "json" {
        assert_human_removal_preview(&stderr, with_agent);
        assert!(stderr.contains("[y/N]"), "{stderr}");
        assert_eq!(removed.stdout, b"Member removed.\n");
        return;
    }
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    let preview: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(
        preview["preview"].as_array().unwrap().len(),
        if with_agent { 3 } else { 2 }
    );
    assert!(lines[1].contains("[y/N]"), "{stderr}");
    assert_eq!(body(removed), json!({"outcome": "done"}));
}

fn assert_human_removal_preview(stderr: &str, with_agent: bool) {
    assert!(
        stderr.contains(&format!(
            "{SECOND_USERNAME} loses access to Removal preview now."
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("{SECOND_USERNAME}'s work stays marked as theirs.")),
        "{stderr}"
    );
    if with_agent {
        assert!(
            stderr.contains(
                "Agent Removal human leaves: 0 goals released, 1 tasks canceled, 0 planned tasks returned, 0 requests withdrawn."
            ),
            "{stderr}"
        );
    }
}

#[tokio::test]
async fn space_delete_returns_deleted_when_typed_name_matches() {
    let server = team().await;
    let space = create(&server, "Deletion preview").await;
    let refused = server.run(&["space", "delete", &space, "--json"]).await;
    assert_eq!(refused.status.code(), Some(1));
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["code"], "space.not_archived");

    assert_success(&server.run(&["space", "archive", &space, "--yes"]).await);
    let refused = server
        .run(&["space", "delete", &space, "--yes", "--json"])
        .await;
    let problem: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(problem["code"], "cli.cancelled");
    assert_eq!(
        problem["preview"][0],
        json!({
            "goals": 0, "tasks": 0, "knowledge_entries": 0, "files": 0,
        })
    );

    let deleted = terminal_answer(
        &server,
        &["space", "delete", &space, "--yes"],
        b"Deletion preview\n",
    )
    .await;
    assert_success(&deleted);
    assert_eq!(deleted.stdout, b"Space deleted.\n");
    assert!(
        String::from_utf8_lossy(&deleted.stderr).contains("Type the space's name to delete it:")
    );
    let repeated = server.run(&["space", "delete", &space, "--json"]).await;
    assert_task_error(&repeated, "json", "not_found.generic");
}

#[tokio::test]
async fn person_change_sets_name_role_and_both() {
    let server = team().await;
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let id = list_items(&listed)
        .into_iter()
        .find(|person| person["username"] == SECOND_USERNAME)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let named = server
        .run(&["person", "change", &id, "--name", "Sam Ortiz"])
        .await;
    assert_success(&named);
    assert_eq!(
        String::from_utf8_lossy(&named.stdout),
        format!("Name: Sam Ortiz\nUsername: {SECOND_USERNAME}\nRole: member\nID: {id}\n")
    );
    let promoted = server
        .run(&["person", "change", &id, "--role", "admin", "--json"])
        .await;
    assert_success(&promoted);
    assert_eq!(
        body(&promoted),
        json!({
            "outcome": "done",
            "person": {
                "id": id,
                "username": SECOND_USERNAME,
                "name": "Sam Ortiz",
                "role": "admin",
                "removed_at": null,
                "left": null,
            }
        })
    );
    let both = server
        .run(&[
            "person",
            "change",
            &id,
            "--name",
            "Sam Updated",
            "--role",
            "member",
        ])
        .await;
    assert_success(&both);
    assert_eq!(
        String::from_utf8_lossy(&both.stdout),
        format!("Name: Sam Updated\nUsername: {SECOND_USERNAME}\nRole: member\nID: {id}\n")
    );
}

#[tokio::test]
async fn person_change_refuses_member() {
    let server = team().await;
    let listed = server.run(&["person", "list", "--json"]).await;
    assert_success(&listed);
    let people = list_items(&listed);
    let target = people
        .iter()
        .find(|person| person["username"] == SECOND_USERNAME)
        .unwrap();
    let id = target["id"].as_str().unwrap();
    let human = server
        .run_as(
            SECOND_USERNAME,
            &["person", "change", id, "--name", "Blocked"],
        )
        .await;
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&human.stderr),
        "Only Team's admins change its people.\n"
    );
    let json = server
        .run_as(
            SECOND_USERNAME,
            &["person", "change", id, "--role", "admin", "--json"],
        )
        .await;
    let error = assert_json_error(&json, 1, "access.role_not_allowed");
    assert_eq!(error["detail"], "Only Team's admins change its people.");
    let after = server.run(&["person", "list", "--json"]).await;
    assert_success(&after);
    assert_eq!(list_items(&after), people);
}

#[tokio::test]
async fn member_add_says_nothing_changed_when_person_is_already_in() {
    let server = team().await;
    let space = create(&server, "Team").await;
    let arguments = ["member", "add", SECOND_USERNAME, "--space", &space];
    assert_success(&server.run(&arguments).await);
    let again = server.run(&arguments).await;
    assert_success(&again);
    let text = String::from_utf8_lossy(&again.stdout);
    let note = format!("\n{SECOND_USERNAME} was already in this space. Nothing changed.\n");
    assert!(text.ends_with(&note), "{text}");
}

#[tokio::test]
async fn agent_ok_and_decline_accept_reader_form_and_refuse_ambiguous_name() {
    let server = team().await;
    let space = create(&server, "Team").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "owner",
            ])
            .await,
    );
    let (owner_harbor_id, _, _) = server.pending_agent_join(&space, "Harbor").await;
    server.agent_as("Harbor", SECOND_USERNAME).await;
    let sponsor = &server.username;
    let qualified = format!("{sponsor}'s Harbor");
    let ok_out = server
        .run_as(
            SECOND_USERNAME,
            &["agent", "ok", &qualified, "--space", &space, "--no-wait"],
        )
        .await;
    assert_eq!(ok_out.status.code(), Some(5), "{ok_out:?}");
    let ok_stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(
        ok_stdout.contains(&format!("Waiting on: {qualified} waits for ")),
        "{ok_stdout}"
    );
    let ok_text = String::from_utf8_lossy(&ok_out.stderr);
    assert!(
        ok_text.contains(&format!("lets {qualified} work in ")),
        "{ok_text}"
    );
    assert_reader_form_decline_and_ambiguity(&server, &space, &owner_harbor_id, &qualified).await;
}

async fn assert_reader_form_decline_and_ambiguity(
    server: &Server,
    space: &str,
    owner_harbor_id: &str,
    qualified: &str,
) {
    let ambiguous = server
        .run_as(
            SECOND_USERNAME,
            &["agent", "decline", "harbor", "--space", space, "--json"],
        )
        .await;
    assert_eq!(ambiguous.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(
        stderr.contains("Several agents named harbor wait for an OK:"),
        "{stderr}"
    );
    assert!(stderr.contains(owner_harbor_id), "{stderr}");
    let declined = server
        .run_as(
            SECOND_USERNAME,
            &["agent", "decline", qualified, "--space", space, "--json"],
        )
        .await;
    assert_success(&declined);
    assert_eq!(body(&declined)["agent"]["id"], owner_harbor_id);
}

#[tokio::test]
async fn agent_ok_replay_accepts_reader_form() {
    let server = team().await;
    let space = create(&server, "Team").await;
    assert_success(
        &server
            .run(&["space", "change", &space, "--agent-ok", "true"])
            .await,
    );
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                &space,
                "--role",
                "owner",
            ])
            .await,
    );
    let (owner_harbor_id, _, _) = server.pending_agent_join(&space, "Harbor").await;
    server
        .web_decide_agent(&owner_harbor_id, &space, "ok")
        .await;
    let qualified = format!("{}'s Harbor", server.username);
    let replay = server
        .run_as(
            SECOND_USERNAME,
            &["agent", "ok", &qualified, "--space", &space, "--json"],
        )
        .await;
    assert_success(&replay);
    assert_eq!(body(&replay)["outcome"], "done");
    assert_eq!(body(&replay)["agent"]["id"], owner_harbor_id);
}

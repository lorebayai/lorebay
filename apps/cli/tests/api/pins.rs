use std::process::Output;
use std::str;
use std::sync::atomic::Ordering;

use reqwest::Method;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::helpers::{
    SECOND_USERNAME, Server, WAIT, assert_json_error, assert_success, body, create, create_entry,
    create_person_request, create_task, knowledge_context, list_items, run_in_home, run_list_hint,
    save_agent_credentials, show_entry, space_path, task_with_agent_files, team,
    upload_task_agent_file,
};
use crate::network::{HOLD_PIN_LOOKUP, LOSE_PIN_WRITE, Proxy};

#[tokio::test]
async fn pins_add_list_move_and_remove_across_kinds_targets_and_pages() {
    let (server, space) = knowledge_context().await;
    assert_pin_text(
        &pin(&server, &space, &["list"]).await,
        "Place\tKind\tTarget\tName\tVersion\nPins: 0\n",
    );
    assert_eq!(
        list_items(&pin(&server, &space, &["list", "--json"]).await),
        [json!({"count": 0})]
    );

    let agent = server.agent("Pins agent").await;
    let task = task_with_agent_files(&server, &space, &agent, "Pin files", "Report ready").await;
    let link = server
        .json(
            Method::POST,
            &format!(
                "{}/tasks/{}/link",
                space_path(&space),
                field(&task, "task_id")
            ),
            json!({"address": "https://example.com/guide", "title": "report.txt"}),
            agent["access_token"].as_str(),
        )
        .await;
    let entry = create_entry(&server, &space, "v1.0/guide.md", "Runbook", "Guide").await;
    assert_pin_text(
        &pin(&server, &space, &["add", "v1.0/guide.md"]).await,
        "Pinned v1.0/guide.md in Team, place 1.\n",
    );
    let file = format!("{}/team/{space}/files/T-1/report.txt?v=1", server.url);
    assert_pin_text(
        &server.run(&["pin", "add", &file, "--version", "1"]).await,
        "Pinned T-1/report.txt v1 in Team, place 2.\n",
    );
    let file_key = field(&task["files"][0], "key").to_ascii_lowercase();
    let repeated = pin(&server, &space, &["add", &file_key, "--json"]).await;
    assert_success(&repeated);
    assert_eq!(body(&repeated)["pin"]["place"], 2);
    assert_eq!(body(&repeated)["pin"]["version"]["number"], 1);
    let link_ref = format!("team/{space}#{}", field(&link, "key"));
    assert_success(&server.run(&["pin", "add", &link_ref]).await);

    let first_pin = &body(&repeated)["pin"];
    assert_pin_list(&server, &space, first_pin, field(&link, "key")).await;
    let second = upload_task_agent_file(&server, &space, &task, &agent, "report.txt").await;
    assert_eq!(second["id"], first_pin["target"]["id"]);
    assert_eq!(second["version"], 2);
    assert_pin_version_change(&server, &space, &file_key, first_pin).await;
    assert_pin_uuid_addresses(&server, &space, field(&task["files"][0], "id")).await;
    assert_pin_moves(&server, &space, &file, field(&link, "key")).await;
    assert_entry_deletion_unpins(&server, &space, &entry).await;
    assert_pin_pages(&server, &space).await;
    assert_live_view_pin(
        &server,
        &space,
        field(&task, "key"),
        field(&task, "task_id"),
    )
    .await;
}

async fn assert_live_view_pin(server: &Server, space: &str, task_key: &str, task_id: &str) {
    let live_view = format!("{}/team/{space}/tasks/{task_key}/live", server.url);
    assert_pin_text(
        &server.run(&["pin", "add", &live_view]).await,
        &format!("Pinned {task_key} in Team, place 28.\n"),
    );
    assert_pin_text(
        &server.run(&["pin", "remove", &live_view]).await,
        &format!("Unpinned {task_key} in Team.\n"),
    );
    assert_pin_text(
        &server.run(&["pin", "add", &live_view]).await,
        &format!("Pinned {task_key} in Team, place 28.\n"),
    );
    assert_pin_text(
        &pin(server, space, &["remove", task_id]).await,
        &format!("Unpinned {task_key} in Team.\n"),
    );
}

async fn assert_pin_list(server: &Server, space: &str, file_pin: &Value, link: &str) {
    let listed = pin(server, space, &["list", "--kind", "file", "--json"]).await;
    let items = list_items(&listed);
    assert_eq!(items, [file_pin.clone(), json!({"count": 3})]);
    let human = pin(server, space, &["list"]).await;
    assert!(text(&human.stdout).contains("2\tfile\tT-1/report.txt\treport.txt\tv1\n"));
    assert!(text(&human.stdout).contains(&format!("3\tlink\t{link}\treport.txt\t\n")));
    assert!(text(&human.stdout).ends_with("Pins: 3\n"));
}

async fn assert_pin_version_change(server: &Server, space: &str, key: &str, first_pin: &Value) {
    assert_pin_text(
        &pin(server, space, &["list", "--kind", "file"]).await,
        "Place\tKind\tTarget\tName\tVersion\n2\tfile\tT-1/report.txt\treport.txt\tv1 · v2 is newer\nPins: 3\n",
    );
    let list = ["list", "--json"];
    let mut expected = json_lines(&pin(server, space, &list).await);
    let mut older = first_pin.clone();
    older["newer"] = json!(2);
    assert_eq!(expected[1], older);

    let add = ["add", key, "--version", "2", "--json"];
    let output = pin(server, space, &add).await;
    assert_success(&output);
    let receipt = body(&output);
    let updated = &receipt["pin"];
    assert_eq!(receipt["outcome"], "done");
    assert_eq!(updated["target"], first_pin["target"]);
    assert_eq!(updated["place"], first_pin["place"]);
    assert_eq!(updated["version"]["number"], 2);
    assert_ne!(
        field(&updated["version"], "id"),
        field(&first_pin["version"], "id")
    );
    assert_eq!(updated.get("newer"), Some(&Value::Null));

    let repeated = pin(server, space, &add).await;
    assert_success(&repeated);
    assert_eq!(body(&repeated), receipt);
    expected[1] = updated.clone();
    assert_eq!(json_lines(&pin(server, space, &list).await), expected);
}

async fn assert_pin_moves(server: &Server, space: &str, file: &str, link: &str) {
    let move_file = ["pin", "move", file, "--to", "1"];
    let move_link = ["move", link, "--to", "1", "--json"];
    let (first, second) = tokio::join!(server.run(&move_file), pin(server, space, &move_link));
    assert_pin_text(&first, "Moved T-1/report.txt to place 1 in Team.\n");
    assert_eq!(body(&second)["pin"]["place"], 1);
    let after = pin(server, space, &["list", "--json"]).await;
    let places: Vec<_> = list_items(&after)
        .into_iter()
        .filter_map(|row| row["place"].as_i64())
        .collect();
    assert_eq!(places, [1, 2, 3]);
    let deleted = create_entry(server, space, "T-1/report.txt", "Old report", "Old").await;
    delete_entry(server, space, &deleted).await;
    assert_pin_text(
        &pin(server, space, &["remove", "T-1/report.txt"]).await,
        "Unpinned T-1/report.txt in Team.\n",
    );
    assert_json_error(
        &server.run(&["pin", "remove", file, "--json"]).await,
        1,
        "pin.not_pinned",
    );
}

async fn assert_pin_uuid_addresses(server: &Server, space: &str, file_id: &str) {
    let entry = create_entry(server, space, "by-id", "By ID", "Guide").await;
    let base = format!("{}/team/{space}", server.url);
    let entry_address = format!("{base}/knowledge/{}", field(&entry, "id"));
    for (verb, args) in [
        ("add", vec![]),
        ("move", vec!["--to", "1"]),
        ("remove", vec![]),
    ] {
        let command = ["pin", verb, &entry_address, "--json"]
            .into_iter()
            .chain(args.iter().copied())
            .collect::<Vec<_>>();
        let output = server.run(&command).await;
        assert_success(&output);
        if verb != "remove" {
            assert_eq!(body(&output)["pin"]["target"]["id"], entry["id"]);
        }
        let wrong_section = format!("{base}/files/{}", field(&entry, "id"));
        let mut command = command;
        command[2] = &wrong_section;
        assert_json_error(&server.run(&command).await, 4, "not_found.generic");
    }
    let file_pin = pin(server, space, &["list", "--kind", "file", "--json"]).await;
    assert_eq!(list_items(&file_pin)[0]["target"]["id"], file_id);
    let request = format!("{base}/requests/{}", field(&entry, "id"));
    assert_json_error(
        &server.run(&["pin", "add", &request, "--json"]).await,
        4,
        "not_found.generic",
    );
}

#[tokio::test]
async fn pins_retry_committed_cli_writes_and_share_an_overlapping_target_lookup() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let path = "retry.md";
    let entry = create_entry(server, &space, path, "Runbook", "Guide").await;
    let key = field(&entry, "key");
    let id = field(&entry, "id");
    let add = ["pin", "add", key, "--space", &space, "--json"];
    let move_pin = [
        "pin", "move", path, "--space", &space, "--to", "1", "--json",
    ];
    let remove = ["pin", "remove", path, "--space", &space, "--json"];
    let route = format!("/api{}/pins", space_path(&space));
    for (args, method, path, payload, status) in [
        (
            &add[..],
            "POST",
            route.clone(),
            json!({"target": key, "version": null}).to_string(),
            201,
        ),
        (
            &move_pin[..],
            "POST",
            format!("{route}/{id}/move"),
            json!({"place": 1}).to_string(),
            200,
        ),
        (
            &remove[..],
            "DELETE",
            format!("{route}/{id}"),
            String::new(),
            200,
        ),
    ] {
        proxy.requests.lock().await.clear();
        proxy.fault.store(LOSE_PIN_WRITE, Ordering::SeqCst);
        assert_json_error(&server.run(args).await, 8, "cli.connection");
        if method == "DELETE" {
            assert_success(
                &server
                    .run(&[
                        "knowledge",
                        "move",
                        key,
                        "--space",
                        &space,
                        "--to",
                        "renamed.md",
                    ])
                    .await,
            );
        }
        let request = format!("{method} {path} HTTP/1.1");
        assert_pin_replay(&proxy, args, &request, &payload, status).await;
    }
    assert_json_error(&server.run(&remove).await, 4, "not_found.generic");
    assert_overlapping_removes(&proxy, &space).await;
}

async fn assert_pin_replay(
    proxy: &Proxy,
    args: &[&str],
    request: &str,
    payload: &str,
    status: u16,
) {
    let replay = proxy.server.run(args).await;
    assert_success(&replay);
    assert_eq!(body(&replay)["outcome"], "done");
    let writes = pin_writes(proxy).await;
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
    assert_eq!(writes[0]["path"], request);
    assert_eq!(writes[0]["body"], payload);
    assert_eq!(writes[0]["status"], status);
    assert!(!field(&writes[0], "key").is_empty());
}

async fn assert_overlapping_removes(proxy: &Proxy, space: &str) {
    let server = &proxy.server;
    let path = "renamed.md";
    assert_success(&pin(server, space, &["add", path]).await);
    proxy.requests.lock().await.clear();
    proxy.fault.store(HOLD_PIN_LOOKUP, Ordering::SeqCst);
    let args = ["pin", "remove", path, "--space", space, "--json"];
    let (first, second) = tokio::join!(server.run(&args), async {
        timeout(WAIT, proxy.pin_lookup_held.notified())
            .await
            .unwrap();
        let second = server.run(&args).await;
        proxy.release_pin_lookup.notify_one();
        second
    });
    for output in [first, second] {
        assert_success(&output);
        assert_eq!(body(&output), json!({"outcome": "done"}));
    }
    let writes = pin_writes(proxy).await;
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
    assert_json_error(&server.run(&args).await, 1, "pin.not_pinned");
}

async fn pin_writes(proxy: &Proxy) -> Vec<Value> {
    proxy
        .requests
        .lock()
        .await
        .iter()
        .filter(|request| field(request, "path").contains("/pins"))
        .cloned()
        .collect()
}

async fn assert_entry_deletion_unpins(server: &Server, space: &str, entry: &Value) {
    assert_json_error(
        &pin(
            server,
            space,
            &["remove", "v1.0/guide.md/history", "--json"],
        )
        .await,
        4,
        "not_found.generic",
    );
    delete_entry(server, space, entry).await;
    let items = list_items(&pin(server, space, &["list", "--json"]).await);
    assert_eq!(items.last(), Some(&json!({"count": 1})));
    assert_eq!(items[0]["target"]["kind"], "link");
}

async fn delete_entry(server: &Server, space: &str, entry: &Value) {
    let key = field(entry, "key");
    let revision = show_entry(server, space, key).await["version"].to_string();
    assert_success(
        &server
            .run(&[
                "knowledge",
                "remove",
                key,
                "--space",
                space,
                "--yes",
                "--version",
                &revision,
            ])
            .await,
    );
}

async fn assert_pin_pages(server: &Server, space: &str) {
    for number in 0..26 {
        let path = format!("page-{number}.md");
        create_entry(server, space, &path, "Page entry", "Page content").await;
        assert_success(&pin(server, space, &["add", &path]).await);
    }
    let human = pin(server, space, &["list", "--kind", "entry"]).await;
    let hint = text(&human.stderr);
    assert!(hint.starts_with(&format!(
        "Next page: lorebay pin list --space 'team/{space}' --kind 'entry' --after '"
    )));
    assert!(text(&human.stdout).ends_with("Pins: 27\n"));
    let first = pin(server, space, &["list", "--kind", "entry", "--json"]).await;
    let next = format!(
        "{} --json",
        hint.trim_end().strip_prefix("Next page: ").unwrap()
    );
    let mut items = json_lines(&first);
    assert_eq!(items.pop(), Some(json!({"next": next})));
    assert_eq!(items.pop(), Some(json!({"count": 27})));
    assert_eq!(items.len(), 25);
    let mut last = json_lines(&run_list_hint(server, &next).await);
    assert_eq!(last.pop(), Some(json!({"count": 27})));
    items.extend(last);
    let paths: Vec<_> = items
        .iter()
        .map(|item| field(&item["target"], "path"))
        .collect();
    assert_eq!(
        paths,
        (0..26)
            .map(|number| format!("page-{number}.md"))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn pins_refuse_wrong_roles_agents_invalid_targets_and_archived_spaces() {
    let server = team().await;
    let space = create(&server, "Ops").await;
    let entry = create_entry(&server, &space, "ops.md", "Ops runbook", "Steps").await;
    let key = field(&entry, "key");
    assert_pin_roles(&server, &space, key).await;
    let agent = server.agent("Pins agent").await;
    let task = create_task(&server, &space, &agent, "Unpinnable task").await;
    let request =
        create_person_request(&server, &space, "pending.md", "Proposed guide", "Steps").await;
    let home = save_agent_credentials(&server, "agent-pins", &agent);
    for command in commands(key) {
        let args = ["pin"]
            .into_iter()
            .chain(command)
            .chain(["--space", &space, "--json"])
            .collect::<Vec<_>>();
        let output = run_in_home(&server, &home, &args, None).await;
        let error = assert_json_error(&output, 1, "caller.person_only");
        assert_eq!(error["detail"], "A person is required");
    }
    for (segment, record) in [("tasks", task), ("requests", request)] {
        let key = field(&record, "key");
        let address = format!("{}/team/{space}/{segment}/{key}", server.url);
        assert_json_error(
            &pin(&server, &space, &["add", key, "--json"]).await,
            2,
            "pin.not_offered",
        );
        assert_json_error(
            &server.run(&["pin", "add", &address, "--json"]).await,
            2,
            "pin.not_offered",
        );
    }

    assert_invalid_pin_targets(&server, &space, key).await;
    assert_success(&server.run(&["space", "archive", &space, "--yes"]).await);
    for command in commands(key).into_iter().skip(1) {
        let mut args = command;
        args.push("--json");
        assert_json_error(&pin(&server, &space, &args).await, 1, "space.archived");
    }
    assert_eq!(
        list_items(&pin(&server, &space, &["list", "--json"]).await).len(),
        2
    );
}

async fn assert_pin_roles(server: &Server, space: &str, key: &str) {
    for (verb, role) in [
        ("add", "viewer"),
        ("change", "contributor"),
        ("change", "admin"),
    ] {
        let change = server
            .run(&[
                "member",
                verb,
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                role,
            ])
            .await;
        assert_success(&change);
        let read = server
            .run_as(
                SECOND_USERNAME,
                &["pin", "list", "--space", space, "--json"],
            )
            .await;
        assert_eq!(body(&read), json!({"count": 0}));
        let add = server
            .run_as(
                SECOND_USERNAME,
                &["pin", "add", key, "--space", space, "--json"],
            )
            .await;
        if role == "admin" {
            assert_success(&add);
        } else {
            assert_json_error(&add, 1, "access.role_not_allowed");
        }
    }
}

async fn assert_invalid_pin_targets(server: &Server, space: &str, key: &str) {
    for to in ["0", "-1", "99"] {
        assert_json_error(
            &pin(server, space, &["move", key, "--to", to, "--json"]).await,
            2,
            "pin.place_out_of_range",
        );
    }
    let other = create_entry(server, space, "other.md", "Other", "Steps").await;
    assert_json_error(
        &pin(server, space, &["remove", field(&other, "key"), "--json"]).await,
        1,
        "pin.not_pinned",
    );
    for target in ["", "ops/../guide.md", "ops//guide.md"] {
        assert_json_error(
            &pin(server, space, &["add", target, "--json"]).await,
            2,
            "cli.usage",
        );
    }
    assert_json_error(
        &pin(server, space, &["add", key, "--version", "0", "--json"]).await,
        2,
        "cli.usage",
    );
    create_entry(server, space, "G-1", "Goal-shaped path", "Steps").await;
    let goal = format!("team/{space}#G-1");
    assert_json_error(
        &server.run(&["pin", "add", &goal, "--json"]).await,
        4,
        "not_found.generic",
    );
    assert_invalid_pin_links(server, space).await;
}

async fn assert_invalid_pin_links(server: &Server, space: &str) {
    let web = &server.url;
    let address = format!("{web}/team/{space}/files/F-1");
    for (target, exit, code) in [
        (format!("{web}/team/{space}"), 2, "cli.usage"),
        (format!("{web}/s/unknown"), 2, "cli.usage"),
        (format!("{web}/f/unknown"), 4, "not_found.generic"),
        (
            format!("https://example.invalid/team/{space}/files/F-1"),
            3,
            "cli.login_required",
        ),
        (format!("{address}?v=0"), 2, "cli.usage"),
        (
            format!("{address}?compare=1"),
            7,
            "server.feature_unsupported",
        ),
    ] {
        assert_json_error(
            &server.run(&["pin", "add", &target, "--json"]).await,
            exit,
            code,
        );
    }
    for args in [
        ["pin", "add", address.as_str(), "--space", space, "--json"],
        [
            "pin",
            "add",
            &format!("{address}?v=1"),
            "--version",
            "2",
            "--json",
        ],
    ] {
        assert_json_error(&server.run(&args).await, 2, "cli.usage");
    }
}

#[tokio::test]
async fn pins_use_short_link_ids_and_accept_path_only_targets() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let server = &proxy.server;
    let space = create(server, "Team").await;
    let space_info = body(&server.run(&["space", "use", &space, "--json"]).await);
    let space_id = field(&space_info, "id");
    let entry = create_entry(server, &space, "old.md", "Entry", "Body").await;
    let agent = server.agent("Short link pins agent").await;
    let task = task_with_agent_files(server, &space, &agent, "Short link file", "Ready").await;
    let file = upload_task_agent_file(server, &space, &task, &agent, "report.txt").await;
    assert_eq!(file["version"], 2);
    let entry_link = field(&entry, "short_link");
    let file_link = field(&file, "short_link");
    let entry_tok = entry_link.rsplit('/').next().unwrap();
    let file_tok = file_link.rsplit('/').next().unwrap();
    let entry_id = field(&entry, "id");
    let file_id = field(&file, "id");
    let by_id = format!("POST /api{}/pins HTTP/1.1", space_path(space_id));
    let by_slug = format!("POST /api{}/pins HTTP/1.1", space_path(&space));
    let file_versioned = format!("{file_link}?v=1");
    let rel_file = format!("/f/{file_tok}?v=1");
    let rel_entry = format!("/k/{entry_tok}");
    assert_short_link_add(
        &proxy,
        &["pin", "add", entry_link, "--json"],
        (
            &by_id,
            json!({"target": format!("/team/{space_id}/knowledge/{entry_id}"), "version": null}),
        ),
        (entry_id, None),
    )
    .await;
    assert_short_link_add(
        &proxy,
        &["pin", "add", &file_versioned, "--json"],
        (
            &by_id,
            json!({"target": format!("/team/{space_id}/files/{file_id}"), "version": 1}),
        ),
        (file_id, Some(1)),
    )
    .await;
    assert_short_link_add(
        &proxy,
        &["pin", "add", &rel_file, "--space", &space, "--json"],
        (&by_slug, json!({"target": rel_file, "version": null})),
        (file_id, Some(1)),
    )
    .await;
    assert_short_link_add(
        &proxy,
        &["pin", "add", &rel_entry, "--space", &space, "--json"],
        (&by_slug, json!({"target": rel_entry, "version": null})),
        (entry_id, None),
    )
    .await;
    let saved_space = server.run(&["pin", "add", &rel_entry, "--json"]).await;
    assert_success(&saved_space);
    assert_eq!(body(&saved_space)["pin"]["target"]["id"], entry_id);
    assert_refused_relative_links(&proxy, &space, (file_tok, entry_tok)).await;
}

async fn assert_refused_relative_links(
    proxy: &Proxy,
    space: &str,
    (file_tok, entry_tok): (&str, &str),
) {
    proxy.requests.lock().await.clear();
    let compare = format!("/f/{file_tok}?compare=1..2");
    let bad_ver = format!("/f/{file_tok}?v=0");
    let conflict = format!("/f/{file_tok}?v=1");
    let entry_ver = format!("/k/{entry_tok}?v=1");
    let entry = format!("/k/{entry_tok}");
    for (args, exit, code) in [
        (
            vec!["pin", "add", &compare, "--space", space, "--json"],
            7,
            "server.feature_unsupported",
        ),
        (
            vec!["pin", "add", &bad_ver, "--space", space, "--json"],
            2,
            "cli.usage",
        ),
        (
            vec![
                "pin",
                "add",
                &conflict,
                "--version",
                "2",
                "--space",
                space,
                "--json",
            ],
            2,
            "cli.usage",
        ),
        (
            vec!["pin", "add", &entry_ver, "--space", space, "--json"],
            2,
            "cli.usage",
        ),
        (
            vec![
                "pin",
                "add",
                &entry,
                "--version",
                "1",
                "--space",
                space,
                "--json",
            ],
            2,
            "cli.usage",
        ),
    ] {
        assert_json_error(&proxy.server.run(&args).await, exit, code);
    }
    assert!(pin_writes(proxy).await.is_empty());
}

async fn assert_short_link_add(
    proxy: &Proxy,
    args: &[&str],
    (request, payload): (&str, Value),
    (target_id, version): (&str, Option<i64>),
) {
    proxy.requests.lock().await.clear();
    let output = proxy.server.run(args).await;
    assert_success(&output);
    let pin = &body(&output)["pin"];
    assert_eq!(pin["target"]["id"], target_id);
    assert_eq!(pin["version"]["number"].as_i64(), version);
    let writes = pin_writes(proxy).await;
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0]["path"], request);
    assert_eq!(writes[0]["body"], payload.to_string());
}

#[tokio::test]
async fn pins_surface_off_hides_help_and_exits_seven() {
    let server = Server::signed_in_with(json!({"release": {"pins": false}})).await;
    let space = create(&server, "Ops").await;
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(
        !text(&help.stdout)
            .lines()
            .any(|line| line.trim_start().starts_with("pin "))
    );
    let group = server.run(&["pin", "--help"]).await;
    assert_success(&group);
    for verb in ["list", "add", "move", "remove"] {
        assert!(
            !text(&group.stdout)
                .lines()
                .any(|line| line.split_whitespace().next() == Some(verb))
        );
    }
    for mut args in commands("F-1") {
        args.push("--json");
        let error = assert_json_error(
            &pin(&server, &space, &args).await,
            7,
            "server.feature_unsupported",
        );
        assert!(error.get("status").is_none());
    }
}

fn commands(key: &str) -> [Vec<&str>; 4] {
    [
        vec!["list"],
        vec!["add", key],
        vec!["move", key, "--to", "1"],
        vec!["remove", key],
    ]
}

async fn pin(server: &Server, space: &str, args: &[&str]) -> Output {
    let args: Vec<_> = ["pin"]
        .into_iter()
        .chain(args.iter().copied())
        .chain(["--space", space])
        .collect();
    server.run(&args).await
}

fn assert_pin_text(output: &Output, expected: &str) {
    assert_success(output);
    assert_eq!(text(&output.stdout), expected);
    assert!(output.stderr.is_empty());
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).unwrap()
}

fn json_lines(output: &Output) -> Vec<Value> {
    assert_success(output);
    text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

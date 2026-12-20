use std::process::Output;
use std::str;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    SECOND_USERNAME, Server, assert_json_error, assert_success, body, create, create_entry,
    create_person_request, create_task, knowledge_context, list_items, next_command, run_in_home,
    run_list_hint, save_agent_credentials, show_entry, space_path, task_with_agent_files, team,
};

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
            json!({"address": "https://example.com/guide", "title": "External guide"}),
            agent["access_token"].as_str(),
        )
        .await;
    let entry = create_entry(&server, &space, "v1.0/guide.md", "Runbook", "Guide").await;
    assert_pin_text(
        &pin(&server, &space, &["add", "v1.0/guide.md"]).await,
        "Pinned v1.0/guide.md in Team, place 1.\n",
    );
    let file = format!("{}/team/{space}/files/T-1/report.txt?v=1", web(&server));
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

    assert_pin_list(
        &server,
        &space,
        &body(&repeated)["pin"],
        field(&link, "key"),
    )
    .await;
    assert_pin_moves(&server, &space, (&file, &file_key), field(&link, "key")).await;
    assert_pin_retries(&server, &space, &entry).await;
    assert_pin_pages(&server, &space).await;
}

async fn assert_pin_list(server: &Server, space: &str, file_pin: &Value, link: &str) {
    let listed = pin(server, space, &["list", "--kind", "file", "--json"]).await;
    let items = list_items(&listed);
    assert_eq!(items, [file_pin.clone(), json!({"count": 3})]);
    let human = pin(server, space, &["list"]).await;
    assert!(text(&human.stdout).contains("2\tfile\tT-1/report.txt\treport.txt\tv1\n"));
    assert!(text(&human.stdout).contains(&format!("3\tlink\t{link}\tExternal guide\t\n")));
    assert!(text(&human.stdout).ends_with("Pins: 3\n"));
}

async fn assert_pin_moves(
    server: &Server,
    space: &str,
    (file, file_key): (&str, &str),
    link: &str,
) {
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
    assert_pin_text(
        &pin(server, space, &["remove", file_key]).await,
        "Unpinned T-1/report.txt in Team.\n",
    );
}

async fn assert_pin_retries(server: &Server, space: &str, entry: &Value) {
    let key = field(entry, "key");
    let id = field(entry, "id");
    let path = "v1.0/guide.md";
    let add = ["pin", "add", key, "--space", space, "--json"];
    let move_pin = ["pin", "move", path, "--to", "1", "--space", space, "--json"];
    let remove = ["pin", "remove", path, "--space", space, "--json"];
    let path = format!("{}/pins", space_path(space));
    let record_path = format!("{path}/{id}");
    let (receipt, pending) = committed_pin(
        server,
        &add,
        (Method::POST, &path, json!({"target": key, "version": null})),
        None,
    )
    .await;
    assert_pin_replay(server, &add, receipt, pending).await;
    let (receipt, pending) = committed_pin(
        server,
        &move_pin,
        (
            Method::POST,
            &format!("{record_path}/move"),
            json!({"place": 1}),
        ),
        Some(id),
    )
    .await;
    assert_pin_replay(server, &move_pin, receipt, pending).await;
    let (receipt, pending) = committed_pin(
        server,
        &remove,
        (Method::DELETE, &record_path, Value::Null),
        Some(id),
    )
    .await;
    assert_eq!(receipt, json!({"outcome": "done"}));
    assert_success(
        &server
            .run(&[
                "knowledge",
                "move",
                key,
                "--space",
                space,
                "--to",
                "renamed.md",
            ])
            .await,
    );
    // The saved target lets a retry find the pin receipt after the path changes.
    assert_pin_replay(server, &remove, receipt, pending).await;
    assert_entry_deletion_unpins(server, space, key).await;
}

async fn assert_entry_deletion_unpins(server: &Server, space: &str, key: &str) {
    assert_success(&pin(server, space, &["add", "renamed.md"]).await);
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
    let items = list_items(&pin(server, space, &["list", "--json"]).await);
    assert_eq!(items.last(), Some(&json!({"count": 1})));
    assert_eq!(items[0]["target"]["kind"], "link");
}

async fn committed_pin(
    server: &Server,
    command: &[&str],
    (method, path, body): (Method, &str, Value),
    id: Option<&str>,
) -> (Value, Value) {
    let key = Uuid::now_v7();
    let args: Vec<_> = command
        .iter()
        .map(|arg| {
            arg.bytes()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
        .collect();
    let mut pending = json!({"command": args, "key": key,
        "created_at": SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()});
    if let Some(id) = id {
        pending["write_target"] = json!({"id": id});
    }
    let credentials = server.credentials();
    let mut request = server
        .client
        .request(
            method,
            format!("{}{path}", field(&credentials["bases"], "api")),
        )
        .bearer_auth(field(&credentials, "access_token"))
        .header("Idempotency-Key", key.to_string());
    if !body.is_null() {
        request = request.json(&body);
    }
    let response = request.send().await.unwrap().error_for_status().unwrap();
    (response.json().await.unwrap(), pending)
}

async fn assert_pin_replay(server: &Server, command: &[&str], receipt: Value, pending: Value) {
    let mut credentials = server.credentials();
    credentials["pending"] = json!([pending]);
    server.save_credentials(&credentials);
    let retry = server.run(command).await;
    assert_success(&retry);
    assert_eq!(body(&retry), receipt);
    assert_eq!(server.credentials()["pending"], json!([]));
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
    assert_eq!(list_items(&first).len(), 26);
    assert_eq!(list_items(&first)[25], json!({"count": 27}));
    let next = next_command(&first).unwrap();
    assert_eq!(
        next,
        format!(
            "{} --json",
            hint.trim_end().strip_prefix("Next page: ").unwrap()
        )
    );
    let final_page = run_list_hint(server, &next).await;
    let items = list_items(&final_page);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["target"]["path"], "page-25.md");
    assert_eq!(items[1], json!({"count": 27}));
    assert!(next_command(&final_page).is_none());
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
        let address = format!("{}/team/{space}/{segment}/{key}", web(&server));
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
    assert_invalid_pin_links(server, space).await;
}

async fn assert_invalid_pin_links(server: &Server, space: &str) {
    let web = web(server);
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
async fn pins_surface_off_hides_help_and_exits_seven() {
    let server = Server::configured(json!({"release": {"pins": false}})).await;
    server.login().await;
    let space = create(&server, "Ops").await;
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(
        !text(&help.stdout)
            .lines()
            .any(|line| line.trim_start().starts_with("pin "))
    );
    for mut args in commands("F-1") {
        args.push("--json");
        let error = assert_json_error(
            &pin(&server, &space, &args).await,
            7,
            "server.feature_unsupported",
        );
        assert!(error.get("status").is_none());
    }
    let mut credentials = server.credentials();
    credentials["surfaces"]
        .as_array_mut()
        .unwrap()
        .push(json!("pins"));
    server.save_credentials(&credentials);
    let stale = pin(&server, &space, &["list", "--json"]).await;
    assert_eq!(
        assert_json_error(&stale, 7, "server.feature_unsupported")["status"],
        501
    );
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

fn web(server: &Server) -> String {
    field(&server.credentials()["bases"], "web").to_owned()
}

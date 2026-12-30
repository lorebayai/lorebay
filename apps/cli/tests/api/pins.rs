use std::process::Output;
use std::str;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_json_error, assert_success, body, create_entry, knowledge_context, list_items,
    run_list_hint, show_entry, space_path, task_with_agent_files, upload_task_agent_file,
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
    assert_json_error(
        &server
            .run(&[
                "pin",
                "add",
                &format!("{entry_address}?compare=1..2"),
                "--json",
            ])
            .await,
        7,
        "server.feature_unsupported",
    );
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

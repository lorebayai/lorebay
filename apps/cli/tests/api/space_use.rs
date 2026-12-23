use std::fs;

use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    CREDENTIALS_FILE, SECOND_USERNAME, Server, add_namespace, api, assert_json_error,
    assert_success, body, create, create_task, next_command,
};

#[tokio::test]
async fn space_use_sets_space_for_later_commands() {
    let server = Server::signed_in().await;
    // The harness's sign-in names no person; one the CLI saves does.
    server.login().await;
    let kept = create(&server, "Annual plans").await;
    let other = create(&server, "Other").await;
    let agent = server.agent("Harbor").await;
    create_task(&server, &kept, &agent, "Kept title").await;
    create_task(&server, &other, &agent, "Other title").await;
    assert_needs_space(&server, &["task", "show", "#T-1"], "T-1 needs its space.").await;
    assert_needs_space(&server, &["task", "list"], "This command needs a space.").await;

    let used = server.run(&["space", "use", &kept, "--json"]).await;
    assert_success(&used);
    let detail = "Commands on this device act in Annual plans unless --space names another.";
    let id = server.credentials()["kept_space"]["id"].clone();
    let expected = json!({"namespace": "team", "id": id, "space": kept,
        "name": "Annual plans", "detail": detail});
    assert_eq!(body(&used), expected);
    let by_id = id.as_str().unwrap();
    let used = server.run(&["space", "use", by_id]).await;
    assert_eq!(String::from_utf8_lossy(&used.stdout), format!("{detail}\n"));
    for key in ["T-1", "#T-1"] {
        assert_eq!(
            task_title(&server, &["task", "show", key]).await,
            "Kept title"
        );
    }
    let listed = server.run(&["task", "list"]).await;
    assert_success(&listed);
    let listed = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.contains("Kept title") && !listed.contains("Other title"));
    let elsewhere = ["task", "show", "T-1", "--space", &other];
    assert_eq!(task_title(&server, &elsewhere).await, "Other title");
    let refused = server.run(&["space", "use", "nowhere", "--json"]).await;
    assert_json_error(&refused, 4, "not_found.generic");
    assert_eq!(
        task_title(&server, &["task", "show", "T-1"]).await,
        "Kept title"
    );

    server.login().await;
    assert_eq!(
        task_title(&server, &["task", "show", "T-1"]).await,
        "Kept title"
    );
}

#[tokio::test]
async fn space_use_keeps_space_for_one_namespace() {
    let server = Server::signed_in().await;
    let kept = create(&server, "Annual plans").await;
    let mut other = add_namespace(&server);
    assert_success(&server.run(&["space", "use", &format!("team/{kept}")]).await);

    let listed = server.run(&["task", "list", "--namespace", "team"]).await;
    assert_success(&listed);
    let elsewhere = ["task", "list", "--namespace", "other"];
    assert_needs_space(&server, &elsewhere, "This command needs a space.").await;
    let ambiguous = server.run(&["task", "list", "--json"]).await;
    assert_eq!(
        assert_json_error(&ambiguous, 2, "cli.usage")["detail"],
        "Choose --namespace from: team, other."
    );

    other["kept_space"] = server.credentials()["kept_space"].clone();
    server.save_credentials(&other);
    assert_success(&server.run(&["logout", "--namespace", "team"]).await);
    let saved: Value =
        serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap()).unwrap();
    assert_eq!(saved["sign_ins"][0]["kept_space"], other["kept_space"]);
    server.login().await;
    let again = ["task", "list", "--namespace", "team"];
    assert_needs_space(&server, &again, "This command needs a space.").await;
}

#[tokio::test]
async fn space_use_keeps_the_space_when_its_slug_passes_to_another() {
    let server = Server::signed_in().await;
    let kept = create(&server, "Annual plans").await;
    let other = create(&server, "Other").await;
    let agent = server.agent("Harbor").await;
    create_task(&server, &kept, &agent, "Kept title").await;
    create_task(&server, &other, &agent, "Other title").await;
    for number in 0..25 {
        create_task(&server, &kept, &agent, &format!("Page {number}")).await;
    }
    assert_success(&server.run(&["space", "use", &kept]).await);

    rename(&server, &kept, "renamed").await;
    rename(&server, &other, &kept).await;

    assert_eq!(
        task_title(&server, &["task", "show", "T-1"]).await,
        "Kept title"
    );
    let listed = server.run(&["task", "list", "--json"]).await;
    let id = server.credentials()["kept_space"]["id"].clone();
    let by_id = format!("--space 'team/{}'", id.as_str().unwrap());
    assert!(next_command(&listed).unwrap().contains(&by_id));
}

#[tokio::test]
async fn space_use_is_not_passed_to_another_person() {
    let server = Server::signed_in().await;
    let kept = create(&server, "Annual plans").await;
    assert_success(&server.run(&["space", "use", &kept]).await);
    let login = server.device_signing_in().await;
    server
        .decide_device_in(&login.code, "confirm", SECOND_USERNAME, "team")
        .await;

    assert_success(&login.finish().await);

    assert_needs_space(&server, &["task", "list"], "This command needs a space.").await;
}

async fn rename(server: &Server, space: &str, slug: &str) {
    let token = server.credentials()["access_token"].clone();
    server
        .json(
            Method::PATCH,
            &api(&format!("/namespaces/team/spaces/{space}")),
            json!({"slug": slug}),
            token.as_str(),
        )
        .await;
}

async fn assert_needs_space(server: &Server, command: &[&str], need: &str) {
    let output = server.run(&[command, &["--json"]].concat()).await;
    assert_eq!(
        assert_json_error(&output, 2, "cli.usage")["detail"],
        format!("{need} Add --space <slug>, or set one with lorebay space use <slug>.")
    );
}

async fn task_title(server: &Server, command: &[&str]) -> Value {
    let output = server.run(&[command, &["--json"]].concat()).await;
    assert_success(&output);
    body(&output)["title"].clone()
}

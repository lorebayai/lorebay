use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{FakeServer, api, assert_json_error, assert_success, body, next_command};

async fn mount_kept_space_tasks(fake: &FakeServer, kept_id: &str) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_rec = json!({"id": kept_id, "slug": "annual-plans", "name": "Annual plans", "role": "admin", "namespace": {"id": fake.namespace_id}});
    for space_ref in ["annual-plans", kept_id] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/{space_ref}"),
            200,
            space_rec.clone(),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/{space_ref}/tasks/T-1"),
            200,
            json!({"key": "T-1", "title": "Kept title"}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/{space_ref}/tasks"),
            200,
            json!({"items": [{"key": "T-1", "title": "Kept title"}], "next_cursor": null}),
        )
        .await;
    }
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/nowhere"),
        404,
        json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."}),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/other/tasks/T-1"),
        200,
        json!({"key": "T-1", "title": "Other title"}),
    )
    .await;
}

#[tokio::test]
async fn space_use_sets_space_for_later_commands() {
    let fake = FakeServer::start().await;
    let kept_id = Uuid::now_v7().to_string();
    mount_kept_space_tasks(&fake, &kept_id).await;
    assert_needs_space(&fake, &["task", "show", "#T-1"], "T-1 needs its space.").await;
    assert_needs_space(&fake, &["task", "list"], "This command needs a space.").await;

    let used = fake.run(&["space", "use", "annual-plans", "--json"]).await;
    assert_success(&used);
    let detail = "Commands on this device act in Annual plans unless --space names another.";
    let id = fake.credentials()["kept_space"]["id"].clone();
    assert_eq!(
        body(&used),
        json!({"namespace": "team", "id": id, "space": "annual-plans", "name": "Annual plans", "detail": detail})
    );
    let by_id = id.as_str().unwrap().to_owned();
    assert_eq!(
        String::from_utf8_lossy(&fake.run(&["space", "use", &by_id]).await.stdout),
        format!("{detail}\n")
    );
    for key in ["T-1", "#T-1"] {
        assert_eq!(
            task_title(&fake, &["task", "show", key]).await,
            "Kept title"
        );
    }
    let listed = String::from_utf8_lossy(&fake.run(&["task", "list"]).await.stdout).into_owned();
    assert!(listed.contains("Kept title") && !listed.contains("Other title"));
    assert_eq!(
        task_title(&fake, &["task", "show", "T-1", "--space", "other"]).await,
        "Other title"
    );
    assert_json_error(
        &fake.run(&["space", "use", "nowhere", "--json"]).await,
        4,
        "not_found.generic",
    );
    assert_eq!(
        task_title(&fake, &["task", "show", "T-1"]).await,
        "Kept title"
    );
}

#[tokio::test]
async fn space_use_keeps_the_space_when_its_slug_passes_to_another() {
    let fake = FakeServer::start().await;
    let kept_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json("GET", &format!("{ns_path}/spaces/annual-plans"), 200, json!({"id": kept_id, "slug": "annual-plans", "name": "Annual plans", "role": "admin", "namespace": {"id": fake.namespace_id}})).await;
    assert_success(&fake.run(&["space", "use", "annual-plans"]).await);
    fake.reset_default().await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{kept_id}"), 200, json!({"id": kept_id, "slug": "renamed", "name": "Annual plans", "role": "admin", "namespace": {"id": fake.namespace_id}})).await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{kept_id}/tasks/T-1"),
        200,
        json!({"key": "T-1", "title": "Kept title"}),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{kept_id}/tasks"),
        200,
        json!({"items": [{"key": "T-1", "title": "Kept title"}], "next_cursor": "p2"}),
    )
    .await;
    assert_eq!(
        task_title(&fake, &["task", "show", "T-1"]).await,
        "Kept title"
    );
    let listed = fake.run(&["task", "list", "--json"]).await;
    let by_id = format!("--space 'team/{kept_id}'");
    assert!(next_command(&listed).unwrap().contains(&by_id));
}

#[tokio::test]
async fn space_use_is_not_passed_to_another_person() {
    let fake = FakeServer::start().await;
    let kept_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!(
            "/api{}",
            api(&format!(
                "/namespaces/{}/spaces/annual-plans",
                fake.namespace_id
            ))
        ),
        200,
        json!({"id": kept_id, "slug": "annual-plans", "name": "Annual plans", "role": "admin", "namespace": {"id": fake.namespace_id}}),
    )
    .await;
    assert_success(&fake.run(&["space", "use", "annual-plans"]).await);
    assert_eq!(fake.credentials()["kept_space"]["id"], kept_id);

    fake.reset_default().await;
    let other_person = Uuid::now_v7().to_string();
    fake.mount_device_login_as("team", &fake.namespace_id, &other_person, "other-tok")
        .await;
    assert_success(
        &fake
            .run(&["login", "--server", &fake.url, "--device", "--no-browser"])
            .await,
    );
    assert_eq!(fake.credentials()["person_id"], other_person);
    assert!(fake.credentials()["kept_space"].is_null());

    assert_needs_space(&fake, &["task", "list"], "This command needs a space.").await;
}

async fn assert_needs_space(fake: &FakeServer, command: &[&str], need: &str) {
    let output = fake.run(&[command, &["--json"]].concat()).await;
    assert_eq!(
        assert_json_error(&output, 2, "cli.usage")["detail"],
        format!("{need} Add --space <slug>, or set one with lorebay space use <slug>.")
    );
}

async fn task_title(fake: &FakeServer, command: &[&str]) -> Value {
    let output = fake.run(&[command, &["--json"]].concat()).await;
    assert_success(&output);
    body(&output)["title"].clone()
}

use std::fs;
use std::io::Write;
use std::process::Output;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, SECOND_USERNAME, Server, WAIT, api, assert_removal, assert_removed,
    assert_space_member, assert_success, assert_task_error, assert_usage, body, create, list_items,
    output_args, run_confirmed_with_preview, team, terminal, terminal_answer,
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
    assert_space_member(&added, "json", "viewer");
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
            let last_change_at = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("last_change_at"));
            assert!(
                last_change_at
                    .as_ref()
                    .is_some_and(|value| value.is_string() || value.is_null()),
                "{last_change_at:?}"
            );
            let goal_health = items[0]
                .as_object_mut()
                .and_then(|item| item.remove("goal_health"));
            assert!(
                goal_health.as_ref().is_some_and(|value| value.is_object()),
                "{goal_health:?}"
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
        let (preview, removed) = run_confirmed_with_preview(
            server,
            &[
                "member",
                "remove",
                SECOND_USERNAME,
                "--space",
                space,
                "--json",
            ],
        )
        .await;
        assert_removal(&preview, &removed, "json");
        assert_removed(server, space).await;
    }
}

#[tokio::test]
async fn commands_preserve_server_validation_and_hidden_space_errors() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space = "team";
    let validation = json!({
        "code": "validation.failed",
        "status": 422,
        "exit_code": 2,
        "detail": "Invalid value.",
        "errors": [{"field": "name", "detail": "Invalid value."}],
    });
    let not_found = json!({
        "code": "not_found.generic",
        "status": 404,
        "exit_code": 4,
        "detail": "It doesn't exist or you don't have access.",
    });
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces"),
        422,
        validation.clone(),
    )
    .await;
    fake.mount_json("GET", &format!("{ns_path}/spaces"), 422, validation.clone())
        .await;
    fake.mount_json("GET", &format!("{ns_path}/people"), 422, validation.clone())
        .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/members"),
        422,
        validation,
    )
    .await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{space}"), 404, not_found)
        .await;

    for mode in ["human", "json"] {
        for arguments in [
            vec!["space", "create", ""],
            vec!["space", "list", "--after", "invalid"],
            vec!["person", "list", "--after", "invalid"],
            vec!["member", "list", "--space", space, "--after", "invalid"],
        ] {
            assert_task_error(
                &fake.run(&output_args(mode, &arguments)).await,
                mode,
                "validation.failed",
            );
        }
        let hidden = fake
            .run(&output_args(mode, &["space", "show", space]))
            .await;
        assert_task_error(&hidden, mode, "not_found.generic");
    }
    assert_usage(
        &fake
            .run(&["space", "list", "--page-size", "0", "--json"])
            .await,
    );
}

#[cfg_attr(
    target_os = "macos",
    ignore = "webbrowser opens the real default browser on macOS and ignores BROWSER"
)]
#[tokio::test]
async fn agent_ok_opens_inbox_and_polls_until_web_decision() {
    let fake = FakeServer::start().await;
    let space = "browser-ok";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (opener, marker) = fake.home.browser_opener();
    let inbox = format!("{}/inbox?namespace={}", fake.url, fake.namespace_id);

    for (name, decision, expected_verb) in [
        ("Web approve", "ok", "approved"),
        ("Web decline", "decline", "declined"),
    ] {
        fake.reset_default().await;
        let _ = fs::remove_file(&marker);
        let req_id = Uuid::now_v7().to_string();
        let encoded = name.replace(' ', "%20");
        fake.mount_json(
            "POST",
            &format!("{ns_path}/agents/{encoded}/ok"),
            202,
            json!({"outcome": "waiting", "key": "R-1", "agent": name, "space": space, "destination": inbox, "request_id": req_id}),
        )
        .await;
        fake.mount_json(
            "GET",
            &format!("{ns_path}/requests/{req_id}"),
            200,
            json!({
                "id": req_id,
                "key": "R-1",
                "status": "resolved",
                "resolution": {
                    "decision": if decision == "ok" { "ok_agent" } else { "decline_agent" },
                    "by": {"name": fake.username},
                    "channel": "on the web",
                    "resolved_at": "2026-12-01T12:00:00Z",
                },
            }),
        )
        .await;

        let child = fake
            .cli(&["agent", "ok", name, "--space", space])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        assert_eq!(fake.home.wait_for_browser_url(&marker).await, inbox);
        let output = timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("R-1 {expected_verb} by "))
                && stdout.contains(" · on the web · "),
            "{stdout}"
        );
    }
}

#[tokio::test]
async fn space_delete_returns_deleted_when_typed_name_matches() {
    let fake = FakeServer::start().await;
    let space = "deletion-preview";
    let id_path = mount_space_deletion(&fake, space).await;
    let refused = fake.run(&["space", "delete", space, "--json"]).await;
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
        "space.not_archived"
    );

    let preview_only = fake
        .run(&["space", "delete", space, "--yes", "--json"])
        .await;
    let problem: Value = serde_json::from_slice(&preview_only.stderr).unwrap();
    assert_eq!(problem["code"], "cli.cancelled");
    assert_eq!(
        problem["preview"][0],
        json!({"goals": 0, "tasks": 0, "knowledge_entries": 0, "files": 0})
    );

    let deleted = terminal_answer(
        &fake.home,
        &["space", "delete", space, "--yes"],
        b"Deletion preview\n",
    )
    .await;
    assert_success(&deleted);
    assert_eq!(deleted.stdout, b"Space deleted.\n");
    assert!(
        String::from_utf8_lossy(&deleted.stderr).contains("Type the space's name to delete it:")
    );

    Mock::given(method("DELETE"))
        .and(path(&id_path))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
    assert_task_error(
        &fake.run(&["space", "delete", space, "--json"]).await,
        "json",
        "not_found.generic",
    );
}

async fn mount_space_deletion(fake: &FakeServer, space: &str) -> String {
    use wiremock::matchers::body_json;
    let space_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let id_path = format!("{ns_path}/spaces/{space_id}");
    fake.mount_json("GET", &format!("{ns_path}/spaces/{space}"), 200, json!({"id": space_id, "slug": space, "name": "Deletion preview", "role": "admin", "namespace": {"id": fake.namespace_id}})).await;
    Mock::given(method("DELETE"))
        .and(path(&id_path))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({"code": "space.not_archived", "status": 409, "exit_code": 1, "detail": "Not archived."})))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    let preview = json!([{"goals": 0, "tasks": 0, "knowledge_entries": 0, "files": 0}]);
    Mock::given(method("DELETE"))
        .and(path(&id_path))
        .and(body_json(json!({"confirm": false})))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({"code": "validation.failed", "preview": preview})),
        )
        .up_to_n_times(2)
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&id_path))
        .and(body_json(
            json!({"confirm": true, "name": "Deletion preview"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    id_path
}

#[tokio::test]
async fn member_remove_returns_not_found_when_previewed_space_is_replaced() {
    let fake = FakeServer::start().await;
    mount_replaced_member_removal(&fake).await;

    let (mut child, mut input) = terminal(
        &fake.home,
        &[
            "--json",
            "member",
            "remove",
            SECOND_USERNAME,
            "--space",
            "general",
        ],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let (mut preview, mut prompt) = (String::new(), String::new());
    timeout(WAIT, async {
        stderr.read_line(&mut preview).await.unwrap();
        stderr.read_line(&mut prompt).await.unwrap();
    })
    .await
    .expect("member remove did not show its confirmation prompt");
    assert!(preview.contains("preview"), "{preview}");
    assert_eq!(
        prompt,
        format!("Remove {SECOND_USERNAME} from general? [y/N]\n")
    );

    input.write_all(b"y\n").unwrap();
    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_task_error(&output, "json", "not_found.generic");

    let roster = fake
        .run(&["member", "list", "--space", "general", "--json"])
        .await;
    assert_success(&roster);
    assert!(
        list_items(&roster)
            .iter()
            .any(|row| row["person"]["username"] == SECOND_USERNAME)
    );
}

async fn mount_replaced_member_removal(fake: &FakeServer) {
    use wiremock::matchers::body_json;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let old_space_id = Uuid::now_v7().to_string();
    let person_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/general"),
        200,
        json!({"id": old_space_id, "slug": "general", "name": "General"}),
    )
    .await;
    let target = format!("{ns_path}/spaces/{old_space_id}/members/{person_id}");
    Mock::given(method("DELETE"))
        .and(path(&target))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            json!({"code": "validation.failed", "preview": [{"kind": "access_loss"}], "confirmation": "confirm-token"}),
        ))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&target))
        .and(body_json(json!({"confirm": true, "confirmation": "confirm-token"})))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
    for s_ref in ["general", old_space_id.as_str()] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/{s_ref}/members"),
            200,
            json!({"items": [{"person": {"id": person_id, "username": SECOND_USERNAME}, "role": "viewer"}], "next_cursor": null}),
        )
        .await;
    }
}

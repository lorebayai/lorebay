use std::fs::File;
use std::io::Write;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    CliHome, FakeServer, WAIT, api, assert_json_error, assert_success, body, terminal,
    terminal_answer,
};
use crate::network::{DROP_TASK_NOT_ME, LOSE_TASK_NOT_ME, Proxy};

const CANCEL_LINE: &str = "This needs confirming. Run it again with --yes.";

async fn asking(home: &CliHome, args: &[&str]) -> (Child, File, Lines<BufReader<ChildStderr>>) {
    let (mut child, keyboard) = terminal(home, args);
    let mut shown = BufReader::new(child.stderr.take().unwrap()).lines();
    let asked = async { while !shown.next_line().await.unwrap().unwrap().ends_with("[y/N]") {} };
    timeout(WAIT, asked).await.unwrap();
    (child, keyboard, shown)
}

#[tokio::test]
async fn request_not_me_takes_back_a_relayed_answer_without_asking() {
    let fake = FakeServer::start().await;
    mount_held_request_not_me(&fake).await;

    let inbox_json = fake.run(&["inbox", "show", "up_1", "--json"]).await;
    assert_success(&inbox_json);
    let command = body(&inbox_json)["not_me_command"]
        .as_str()
        .unwrap()
        .to_owned();
    let shown = fake.run(&["inbox", "show", "up_1"]).await;
    assert_success(&shown);
    assert!(String::from_utf8_lossy(&shown.stdout).ends_with(&format!("Not me: {command}\n")));

    let output = fake
        .run(&["request", "not-me", "R-1", "--space", "team", "--json"])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    assert_eq!(body(&output)["key"], "R-1");
    assert_eq!(body(&output)["status"], "pending");
}

async fn mount_held_request_not_me(fake: &FakeServer) {
    let space_id = Uuid::now_v7().to_string();
    let decision_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_path = format!("{ns_path}/spaces/team");
    fake.mount_json(
        "GET",
        &format!("{ns_path}/inbox"),
        200,
        json!({"items": [{"id": "up_1", "kind": "relayed"}], "next_cursor": null}),
    )
    .await;
    fake.mount_json("GET", &format!("{ns_path}/inbox/up_1"), 200, json!({"id": "up_1", "kind": "relayed", "not_me_command": "lorebay request not-me R-1 --space team", "records": []})).await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space_id}"),
        200,
        json!({"id": space_id, "slug": "team"}),
    )
    .await;
    fake.mount_json("GET", &format!("{space_path}/requests/R-1"), 200, json!({
        "id": req_id, "key": "R-1", "kind": "question", "status": "resolved", "space": {"id": space_id, "slug": "team"},
        "resolution": {"decision": "answer_request", "not_me": {"state": "available", "decision": decision_id, "mode": "hold"}},
    })).await;
    fake.mount_json("POST", &format!("{ns_path}/spaces/{space_id}/requests/{req_id}/not-me"), 200, json!({"key": "R-1", "status": "pending", "waits_on": {"id": fake.person_id, "name": fake.username}})).await;
}

#[tokio::test]
async fn request_not_me_does_not_replay_another_runs_completed_receipt() {
    let fake = FakeServer::start().await;
    let space_id = Uuid::now_v7().to_string();
    let req_id = Uuid::now_v7().to_string();
    let entry_id = Uuid::now_v7().to_string();
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_path = format!("{ns_path}/spaces/team");
    mount_knowledge_not_me_race(&fake, &ns_path, (&space_id, &req_id, &entry_id)).await;

    let args = ["request", "not-me", "R-1", "--space", "team", "--json"];
    let (mut first, mut keyboard, _) = asking(&fake.home, &args).await;
    assert_success(&terminal_answer(&fake.home, &args, b"y\n").await);

    Mock::given(method("POST"))
        .and(path(format!("{ns_path}/spaces/{space_id}/knowledge/{entry_id}/not-me")))
        .and(body_json(json!({"version": 2, "confirm": true})))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
    keyboard.write_all(b"y\n").unwrap();
    assert!(
        !timeout(WAIT, first.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );

    fake.mount_json("GET", &format!("{space_path}/requests/R-1"), 200, json!({"id": req_id, "key": "R-1", "kind": "knowledge", "status": "pending", "space": {"id": space_id, "slug": "team"}, "resolution": null, "acknowledged": null})).await;
    assert_json_error(&fake.run(&args).await, 1, "cli.nothing_to_take_back");
    assert_eq!(fake.credentials()["pending"], json!([]));
}

async fn mount_knowledge_not_me_race(
    fake: &FakeServer,
    ns_path: &str,
    (space_id, req_id, entry_id): (&str, &str, &str),
) {
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space_id}"),
        200,
        json!({"id": space_id, "slug": "team"}),
    )
    .await;
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/spaces/team/requests/R-1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": req_id, "key": "R-1", "kind": "knowledge", "status": "resolved", "space": {"id": space_id, "slug": "team"},
            "resolution": {"decision": "approve_knowledge", "not_me": {"state": "available", "operation": "not_me_knowledge", "entry": {"id": entry_id, "key": "K-1"}, "version": 2}},
        })))
        .up_to_n_times(2)
        .mount(&fake.server)
        .await;
    let route = format!("{ns_path}/spaces/{space_id}/knowledge/{entry_id}/not-me");
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(json!({"version": 2, "confirm": false})))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({"code": "validation.failed", "preview": ["Restore v1"]})),
        )
        .mount(&fake.server)
        .await;
    Mock::given(method("POST")).and(path(&route)).and(body_json(json!({"version": 2, "confirm": true})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"entry": {"version": 3}, "request": {"key": "R-1", "status": "pending", "waits_on": {"name": fake.username}}})))
        .up_to_n_times(1)
        .mount(&fake.server).await;
}

fn task_args<'a>(
    target: &'a str,
    space: Option<&'a str>,
    id: &'a str,
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec!["task", "not-me", target, "--decision", id];
    if let Some(space) = space {
        args.extend(["--space", space]);
    }
    args.extend_from_slice(extra);
    args
}

fn assert_stderr_lines(stderr: &[u8], expected: &[String], tail: &[&str]) {
    let text = String::from_utf8_lossy(stderr);
    let mut want: Vec<&str> = expected.iter().map(String::as_str).collect();
    want.extend_from_slice(tail);
    assert_eq!(text.lines().collect::<Vec<_>>(), want, "{text}");
}

async fn mount_task_not_me(fake: &FakeServer, vid: &str, preview: Vec<String>) -> String {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let task_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/tasks/T-1"),
        200,
        json!({"task_id": task_id, "key": "T-1", "space": {"id": space_id, "slug": "team"}}),
    )
    .await;
    let route = format!("{ns_path}/spaces/{space_id}/tasks/{task_id}/not-me");
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(json!({"decision": vid})))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({"code": "validation.failed", "preview": preview})),
        )
        .mount(&fake.server)
        .await;
    route
}

#[tokio::test]
async fn task_not_me_changes_nothing_without_terminal() {
    let fake = FakeServer::start().await;
    let vid = Uuid::now_v7().to_string();
    let expected = vec!["Take back acceptance on T-1.".to_owned()];
    mount_task_not_me(&fake, &vid, expected.clone()).await;

    let out = fake.run(&task_args("T-1", Some("team"), &vid, &[])).await;
    assert_eq!(out.status.code(), Some(2));
    assert_stderr_lines(&out.stderr, &expected, &[CANCEL_LINE]);
}

#[tokio::test]
async fn task_not_me_nonterminal_and_overlapping_retries_replay() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let vid = Uuid::now_v7().to_string();
    let expected = vec!["Take back acceptance on T-1.".to_owned()];
    let route = mount_task_not_me(&proxy.server, &vid, expected.clone()).await;
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(
            json!({"decision": vid, "confirm": true, "preview": expected}),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"key": "T-1", "version": 1, "review_words": "unreviewed"})),
        )
        .mount(&proxy.server.server)
        .await;

    let args = task_args("T-1", Some("team"), &vid, &[]);
    proxy.fault.store(LOSE_TASK_NOT_ME, Ordering::SeqCst);
    let lost = terminal_answer(&proxy.server.home, &args, b"y\n").await;
    assert_eq!(lost.status.code(), Some(8));

    let out = proxy.server.run(&args).await;
    assert_eq!(out.status.code(), Some(2));
    assert_stderr_lines(&out.stderr, &expected, &[CANCEL_LINE]);

    let (mut first, mut first_keys, _) = asking(&proxy.server.home, &args).await;
    let (mut second, mut second_keys, _) = asking(&proxy.server.home, &args).await;
    first_keys.write_all(b"y\n").unwrap();
    assert!(
        timeout(WAIT, first.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    second_keys.write_all(b"y\n").unwrap();
    assert!(
        timeout(WAIT, second.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let keyed: Vec<_> = proxy
        .requests
        .lock()
        .await
        .iter()
        .filter(|req| !req["key"].as_str().unwrap_or_default().is_empty())
        .cloned()
        .collect();
    assert_eq!(keyed.len(), 3);
    assert_eq!(keyed[0]["key"], keyed[1]["key"]);
    assert_eq!(keyed[0]["key"], keyed[2]["key"]);
}

#[tokio::test]
async fn task_not_me_rejected_overlap_retry_shows_new_preview() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let vid = Uuid::now_v7().to_string();
    let (old_preview, fresh_preview) = (
        vec!["Old preview".to_owned()],
        vec!["Fresh preview after claim".to_owned()],
    );
    mount_overlap_preview(&proxy.server, &vid, &old_preview, &fresh_preview).await;

    let args = task_args("T-1", Some("team"), &vid, &[]);
    proxy.fault.store(DROP_TASK_NOT_ME, Ordering::SeqCst);
    assert_eq!(
        terminal_answer(&proxy.server.home, &args, b"y\n")
            .await
            .status
            .code(),
        Some(8)
    );

    let (mut first, mut first_keys, _) = asking(&proxy.server.home, &args).await;
    let (mut second, mut second_keys, _) = asking(&proxy.server.home, &args).await;
    first_keys.write_all(b"y\n").unwrap();
    assert_eq!(
        timeout(WAIT, first.wait()).await.unwrap().unwrap().code(),
        Some(1)
    );
    second_keys.write_all(b"n\n").unwrap();
    assert_eq!(
        timeout(WAIT, second.wait()).await.unwrap().unwrap().code(),
        Some(2)
    );

    let next = proxy.server.run(&args).await;
    assert_eq!(next.status.code(), Some(2));
    assert_stderr_lines(&next.stderr, &fresh_preview, &[CANCEL_LINE]);
}

async fn mount_overlap_preview(
    fake: &FakeServer,
    vid: &str,
    old_preview: &[String],
    fresh_preview: &[String],
) {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let task_id = Uuid::now_v7().to_string();
    let route = format!("{ns_path}/spaces/{space_id}/tasks/{task_id}/not-me");
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/team/tasks/T-1"),
        200,
        json!({"task_id": task_id, "key": "T-1", "space": {"id": space_id, "slug": "team"}}),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(json!({"decision": vid})))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({"code": "validation.failed", "preview": old_preview})),
        )
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(json!({"decision": vid})))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({"code": "validation.failed", "preview": fresh_preview})),
        )
        .mount(&fake.server)
        .await;
    Mock::given(method("POST")).and(path(&route)).and(body_json(json!({"decision": vid, "confirm": true, "preview": old_preview})))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({"code": "request.preview_changed", "status": 409, "exit_code": 1, "detail": "Preview changed."})))
        .mount(&fake.server).await;
}

#[tokio::test]
async fn task_not_me_takes_back_nothing_when_preview_changed() {
    let fake = FakeServer::start().await;
    let vid = Uuid::now_v7().to_string();
    let preview = vec!["Initial preview".to_owned()];
    let route = mount_task_not_me(&fake, &vid, preview.clone()).await;
    Mock::given(method("POST"))
        .and(path(&route))
        .and(body_json(json!({"decision": vid, "confirm": true, "preview": preview})))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({"code": "request.preview_changed", "status": 409, "exit_code": 1, "detail": "Preview changed."})))
        .mount(&fake.server)
        .await;

    let args = task_args("T-1", Some("team"), &vid, &["--json"]);
    let (mut child, mut keys, mut err) = asking(&fake.home, &args).await;
    keys.write_all(b"y\n").unwrap();
    let mut last = String::new();
    while let Some(line) = err.next_line().await.unwrap() {
        if !line.is_empty() {
            last = line;
        }
    }
    assert!(
        !timeout(WAIT, child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert_eq!(
        serde_json::from_str::<Value>(&last).unwrap()["code"],
        "request.preview_changed"
    );
}

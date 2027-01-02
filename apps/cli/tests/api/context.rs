use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, atomic::Ordering};

use lorebay_types::PERSONAL_CONTEXT_DISCLOSURE;
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, api, assert_json_error, assert_set_exit_8_replay, assert_set_stdin_and_file,
    assert_success, assert_tz_display, body, clear_cached_spaces, propose_knowledge_args,
    run_in_home, stdout_json_lines,
};
use crate::network::{LOSE_CONTEXT_WRITE, Proxy};

fn space_record(id: &str, slug: &str, name: &str, namespace_id: &str) -> Value {
    json!({"id": id, "slug": slug, "name": name, "role": "admin", "namespace": {"id": namespace_id}})
}

async fn mount_context_space(fake: &FakeServer, space_id: &str, slug: &str) -> String {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let rec = space_record(space_id, slug, "Annual plans", &fake.namespace_id);
    for suffix in [slug, space_id] {
        fake.mount_json(
            "GET",
            &format!("{ns_path}/spaces/{suffix}"),
            200,
            rec.clone(),
        )
        .await;
    }
    ns_path
}

#[tokio::test]
async fn context_set_saves_from_text_stdin_and_file_with_disclosure_and_local_time() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space_id = Uuid::now_v7().to_string();
    let ns_path = mount_context_space(&proxy.server, &space_id, "annual-plans").await;
    let ctx_path = format!("{ns_path}/spaces/annual-plans/personal-context");
    let (rev0, rev1, rev2) = (
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
        Uuid::now_v7().to_string(),
    );
    let space_rec = space_record(
        &space_id,
        "annual-plans",
        "Annual plans",
        &proxy.server.namespace_id,
    );
    Mock::given(method("GET"))
        .and(path(&ctx_path))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"revision": rev0, "text": null, "updated_at": "2026-12-01T12:00:00Z"}),
        ))
        .up_to_n_times(1)
        .mount(&proxy.server.server)
        .await;
    Mock::given(method("POST")).and(path(&ctx_path)).respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done", "space": space_rec, "revision": rev1, "text": "Line 1", "updated_at": "2026-12-01T12:00:00Z"}))).up_to_n_times(1).mount(&proxy.server.server).await;

    clear_cached_spaces(&proxy.server.home);
    proxy.record_space_gets.store(true, Ordering::SeqCst);
    proxy.requests.lock().await.clear();
    let saved = proxy
        .server
        .run(&[
            "context",
            "set",
            "--space",
            "annual-plans",
            "--revision",
            &rev0,
            "--text",
            "Line 1",
        ])
        .await;
    assert_success(&saved);
    assert!(String::from_utf8_lossy(&saved.stderr).contains(PERSONAL_CONTEXT_DISCLOSURE));
    assert!(
        String::from_utf8_lossy(&saved.stdout)
            .contains("Personal context saved in Annual plans.\nRevision ")
    );
    let reqs = proxy.requests.lock().await.clone();
    assert!(reqs[0]["path"].as_str().unwrap().starts_with("GET "));
    assert!(reqs[1]["path"].as_str().unwrap().starts_with("POST "));

    proxy.server.mount_json("GET", &ctx_path, 200, json!({"revision": rev1, "text": "Line 1\nLine 2", "updated_at": "2026-12-01T12:00:00Z"})).await;
    proxy.server.mount_json("POST", &ctx_path, 200, json!({"outcome": "done", "changed": false, "space": space_rec, "revision": rev2, "text": "Line 1\nLine 2", "updated_at": "2026-12-01T12:00:00Z"})).await;
    assert_set_stdin_and_file(&proxy.server.home, "annual-plans", &rev1).await;
    assert_tz_display(&proxy.server.home, "annual-plans").await;
}

#[tokio::test]
async fn context_delete_previews_cancels_without_tty_and_confirms() {
    let fake = FakeServer::start().await;
    let space_id = Uuid::now_v7().to_string();
    let ns_path = mount_context_space(&fake, &space_id, "annual-plans").await;
    let ctx_path = format!("{ns_path}/spaces/{space_id}/personal-context");
    let rev1 = Uuid::now_v7().to_string();
    Mock::given(method("DELETE"))
        .and(path(&ctx_path))
        .and(body_partial_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({"code": "validation.failed", "status": 422, "exit_code": 2, "detail": "Confirm deletion.", "preview": [{"space": "Annual plans", "effect": "Deletes Personal context."}]})))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&ctx_path))
        .and(body_partial_json(json!({"confirm": true})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .mount(&fake.server)
        .await;

    let cancelled = fake
        .run(&[
            "context",
            "delete",
            "--space",
            "annual-plans",
            "--revision",
            &rev1,
            "--json",
        ])
        .await;
    assert_eq!(
        assert_json_error(&cancelled, 2, "cli.cancelled")["preview"][0]["space"],
        "Annual plans"
    );
    let deleted = fake
        .run(&[
            "context",
            "delete",
            "--space",
            "annual-plans",
            "--revision",
            &rev1,
            "--yes",
        ])
        .await;
    assert_success(&deleted);
    assert!(String::from_utf8_lossy(&deleted.stderr).contains("Space: Annual plans"));
    assert_eq!(deleted.stdout, b"Personal context deleted.\n");
}

#[tokio::test]
async fn context_propose_knowledge_previews_cancels_and_shares_lines() {
    let fake = FakeServer::start().await;
    let space_id = Uuid::now_v7().to_string();
    let ns_path = mount_context_space(&fake, &space_id, "annual-plans").await;
    let propose_path = format!("{ns_path}/spaces/{space_id}/personal-context/propose");
    let rev1 = Uuid::now_v7().to_string();
    mount_propose_preview(&fake, &propose_path, "notes/beta.md", ("Beta.md", "Beta")).await;
    mount_propose_preview(
        &fake,
        &propose_path,
        "notes/team.md",
        ("Team.md", "Alpha\nBeta"),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(&propose_path))
        .and(body_partial_json(json!({"confirm": true})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"outcome": "done", "requests": [{"key": "R-1", "removed": ["1 secret removed from the summary. Rotate it."]}]})))
        .mount(&fake.server)
        .await;

    let cancelled = fake
        .run(&propose_knowledge_args(
            "annual-plans",
            &rev1,
            ("2", "notes/beta.md", "Beta summary"),
            &[],
        ))
        .await;
    assert_eq!(cancelled.status.code(), Some(2));
    let cancel_err = String::from_utf8_lossy(&cancelled.stderr);
    for expected in [
        "Path: notes/beta.md",
        "Name: Beta.md",
        "Audience:",
        "Body:\nBeta",
        "Run it again with --yes.",
    ] {
        assert!(cancel_err.contains(expected), "{cancel_err}");
    }
    let shared = fake
        .run(&propose_knowledge_args(
            "annual-plans",
            &rev1,
            ("1-2", "notes/team.md", "Team sk-proj-0123456789abcdef"),
            &["--yes"],
        ))
        .await;
    assert_success(&shared);
    let (stderr, stdout) = (
        String::from_utf8_lossy(&shared.stderr),
        String::from_utf8_lossy(&shared.stdout),
    );
    assert!(
        stderr.contains("Path: notes/team.md")
            && stderr.contains("Body:\nAlpha\nBeta")
            && stderr.contains("1 secret removed from the summary. Rotate it.")
    );
    assert!(stdout.contains("Key: R-1") && stdout.contains("Your Personal context is unchanged."));
}

async fn mount_propose_preview(
    fake: &FakeServer,
    route: &str,
    entry_path: &str,
    (name, body_text): (&str, &str),
) {
    Mock::given(method("POST"))
        .and(path(route))
        .and(body_partial_json(json!({"confirm": false, "path": entry_path})))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "code": "validation.failed",
            "status": 422,
            "exit_code": 2,
            "detail": "Confirm.",
            "preview": [{"path": entry_path, "name": name, "audience": "Space members", "body": body_text}],
        })))
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn context_json_error_includes_removed_and_never_echoes_secret() {
    let fake = FakeServer::start().await;
    let space_id = Uuid::now_v7().to_string();
    let ns_path = mount_context_space(&fake, &space_id, "annual-plans").await;
    let rev1 = Uuid::now_v7().to_string();
    fake.mount_json("POST", &format!("{ns_path}/spaces/annual-plans/personal-context"), 422, json!({"code": "validation.failed", "status": 422, "exit_code": 2, "detail": "Too long.", "removed": [{"kind": "secret"}]})).await;
    fake.mount_json("POST", &format!("{ns_path}/spaces/{space_id}/personal-context/propose"), 422, json!({"code": "validation.failed", "status": 422, "exit_code": 2, "detail": "Too long.", "removed": [{"field": "summary"}]})).await;

    let secret = "sk-proj-neversecretvalue0123456789";
    let too_long = format!("{} {secret}", "a".repeat(2005));
    let set_err = fake
        .run(&[
            "context",
            "set",
            "--space",
            "annual-plans",
            "--revision",
            &rev1,
            "--text",
            &too_long,
            "--json",
        ])
        .await;
    assert!(!String::from_utf8_lossy(&set_err.stderr).contains(secret));
    assert_eq!(
        assert_json_error(&set_err, 2, "validation.failed")["removed"][0]["kind"],
        "secret"
    );

    let sum_secret = "sk-proj-summarysecret0123456789";
    let long_sum = format!("{} {sum_secret}", "b".repeat(120));
    let share_err = fake
        .run(&[
            "context",
            "propose-knowledge",
            "--lines",
            "1",
            "--path",
            "notes/one.md",
            "--summary",
            &long_sum,
            "--space",
            "annual-plans",
            "--revision",
            &rev1,
            "--yes",
            "--json",
        ])
        .await;
    assert!(!String::from_utf8_lossy(&share_err.stderr).contains(sum_secret));
    assert_eq!(
        assert_json_error(&share_err, 2, "validation.failed")["removed"][0]["field"],
        "summary"
    );
}

async fn mount_context_replay_mock(fake: &FakeServer, ctx_path: &str, rev1: &str) {
    let seen_keys = Arc::new(Mutex::new(HashSet::new()));
    let rev1 = rev1.to_owned();
    Mock::given(method("POST"))
        .and(path(ctx_path))
        .respond_with(move |req: &wiremock::Request| {
            let key = req
                .headers
                .get("idempotency-key")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            let replayed = !key.is_empty() && !seen_keys.lock().unwrap().insert(key);
            ResponseTemplate::new(200).set_body_json(json!({
                "outcome": "done", "replayed": replayed, "revision": rev1, "text": "Private secret-marker-xyz"
            }))
        })
        .mount(&fake.server)
        .await;
}

#[tokio::test]
async fn context_set_exit_8_rerun_replays_with_zero_secrets_in_store() {
    let proxy = Proxy::start().await;
    proxy.login().await;
    let space = "annual-plans";
    let space_id = Uuid::now_v7().to_string();
    let ns_path = mount_context_space(&proxy.server, &space_id, space).await;
    let ctx_path = format!("{ns_path}/spaces/{space}/personal-context");
    let (rev0, rev1) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    proxy
        .server
        .mount_json(
            "GET",
            &ctx_path,
            200,
            json!({"revision": rev1, "text": "Changed rerun"}),
        )
        .await;
    mount_context_replay_mock(&proxy.server, &ctx_path, &rev1).await;

    let secret_text = "Private secret-marker-xyz";
    let file_path = proxy.server.home.directory.path().join("secret-path.txt");
    fs::write(&file_path, secret_text).unwrap();
    let file_str = file_path.to_str().unwrap().to_owned();
    clear_cached_spaces(&proxy.server.home);
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    let rev = assert_set_exit_8_replay(
        &proxy.server.home,
        space,
        &rev0,
        &["--text", secret_text],
        (None, secret_text),
    )
    .await;
    assert_eq!(proxy.server.credentials()["spaces"][0]["space_slug"], space);
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    let rev = assert_set_exit_8_replay(
        &proxy.server.home,
        space,
        &rev,
        &["--body-file", "-"],
        (Some(secret_text.as_bytes()), secret_text),
    )
    .await;
    proxy.fault.store(LOSE_CONTEXT_WRITE, Ordering::SeqCst);
    assert_set_exit_8_replay(
        &proxy.server.home,
        space,
        &rev,
        &["--body-file", &file_str],
        (None, secret_text),
    )
    .await;
    let requests = proxy.requests.lock().await;
    assert_eq!(requests.len(), 6);
    for pair in requests.as_chunks::<2>().0 {
        assert!(!pair[0]["key"].as_str().unwrap().is_empty());
        assert_eq!(pair[0]["key"], pair[1]["key"]);
    }
}

#[tokio::test]
async fn agent_cli_renders_session_start_and_space_context_on_record_and_list() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (gated, open) = ("gated", "open");
    let rev1 = Uuid::now_v7().to_string();
    mount_delivery_routes(&fake, &ns_path, (gated, open), &rev1).await;

    let agent_home = fake.home.directory.path().join("a1");
    fake.seed_credentials(&agent_home);
    assert_delivery_on_records(&fake, &agent_home, (gated, open), &rev1).await;
    assert_delivery_on_lists(&fake, &agent_home, (gated, open)).await;
    assert_delivery_on_results_and_open(&fake, &agent_home, open).await;
}

async fn mount_delivery_routes(
    fake: &FakeServer,
    ns_path: &str,
    (gated, open): (&str, &str),
    rev1: &str,
) {
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{gated}"),
        200,
        space_record(
            &Uuid::now_v7().to_string(),
            gated,
            "Gated",
            &fake.namespace_id,
        ),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{open}"),
        200,
        space_record(
            &Uuid::now_v7().to_string(),
            open,
            "Open",
            &fake.namespace_id,
        ),
    )
    .await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{gated}/personal-context"), 200, json!({"revision": rev1, "text": "Prefer terse replies", "session_start": {"text": "You are working in Gated."}})).await;
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{open}/personal-context/proposals"),
        201,
        json!({"outcome": "done", "space_context": {"text": "You are working in Open."}}),
    )
    .await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{gated}/knowledge"), 200, json!({"items": [], "next_cursor": null, "session_start": {"text": "You are working in Gated."}})).await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{open}/tasks"), 200, json!({"items": [{"key": "T-1", "title": "Task"}], "next_cursor": null, "space_context": {"text": "You are working in Open."}})).await;
    let entries: Vec<Value> = (0..25)
        .map(|i| json!({"key": format!("K-{}", i + 1), "path": format!("p-{i}.md")}))
        .collect();
    fake.mount_json("GET", &format!("{ns_path}/spaces/{open}/knowledge"), 200, json!({"items": entries, "next_cursor": "p2", "space_context": {"text": "You are working in Open."}})).await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{open}/tasks/T-1"), 200, json!({"key": "T-1", "result_version": 1, "results": {"items": [{"version": 1, "agent_name": "Result agent", "review_words": "unreviewed", "created_at": "2026-12-01T12:00:00Z", "result": {"headline": "Attempt 1"}}], "next_cursor": null}, "space_context": {"text": "You are working in Open."}})).await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{open}/requests/R-1"), 200, json!({"id": Uuid::now_v7(), "key": "R-1", "kind": "knowledge", "proposals": [{"id": Uuid::now_v7(), "kind": "change", "entry": {"key": "K-1"}, "entry_key": "K-1"}], "space_context": {"text": "You are working in Open."}})).await;
    fake.mount_json("GET", &format!("{ns_path}/spaces/{open}/knowledge/K-1"), 200, json!({"id": Uuid::now_v7(), "key": "K-1", "path": "p-0.md", "version": 1, "content": "Body"})).await;
}

async fn assert_delivery_on_records(
    fake: &FakeServer,
    agent_home: &Path,
    (gated, open): (&str, &str),
    rev1: &str,
) {
    let plain_rec = run_in_home(
        &fake.home,
        agent_home,
        &["context", "show", "--space", gated],
        None,
    )
    .await;
    assert_success(&plain_rec);
    let rec_out = String::from_utf8_lossy(&plain_rec.stdout);
    assert!(
        rec_out.find("Personal context · Gated").unwrap()
            < rec_out.find("Prefer terse replies").unwrap()
    );
    assert!(
        rec_out.find("Prefer terse replies").unwrap()
            < rec_out.find("You are working in Gated.").unwrap()
    );
    let json_rec = run_in_home(
        &fake.home,
        agent_home,
        &[
            "context",
            "propose",
            "--space",
            open,
            "--revision",
            rev1,
            "--text",
            "Idea",
            "--json",
        ],
        None,
    )
    .await;
    assert!(
        body(&json_rec)["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
    let gated_rec = run_in_home(
        &fake.home,
        agent_home,
        &["context", "show", "--space", gated, "--json"],
        None,
    )
    .await;
    assert!(
        body(&gated_rec)["session_start"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Gated.")
    );
}

async fn assert_delivery_on_lists(
    fake: &FakeServer,
    agent_home: &Path,
    (gated, open): (&str, &str),
) {
    let start_list = run_in_home(
        &fake.home,
        agent_home,
        &["knowledge", "list", "--space", gated, "--json"],
        None,
    )
    .await;
    assert!(
        stdout_json_lines(&start_list)[0]["session_start"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Gated.")
    );
    let plain_list = run_in_home(
        &fake.home,
        agent_home,
        &["task", "list", "--space", open],
        None,
    )
    .await;
    let list_out = String::from_utf8_lossy(&plain_list.stdout);
    assert!(
        list_out.find("Group\tKey\tTitle").unwrap()
            < list_out.find("You are working in Open.").unwrap()
    );
    let json_list = run_in_home(
        &fake.home,
        agent_home,
        &["knowledge", "list", "--space", open, "--json"],
        None,
    )
    .await;
    let lines = stdout_json_lines(&json_list);
    assert_eq!(lines.len(), 27);
    assert!(
        lines[25]["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
    assert!(lines[26]["next"].is_string());
}

async fn assert_delivery_on_results_and_open(fake: &FakeServer, agent_home: &Path, open: &str) {
    assert_delivery_record(
        fake,
        agent_home,
        &["task", "show", "T-1", "--space", open, "--results"],
        "v1 · ",
        1,
    )
    .await;
    assert_delivery_record(
        fake,
        agent_home,
        &["open", "R-1", "--space", open],
        "Key: R-1",
        0,
    )
    .await;
}

async fn assert_delivery_record(
    fake: &FakeServer,
    agent_home: &Path,
    args: &[&str],
    needle: &str,
    json_idx: usize,
) {
    let plain = run_in_home(&fake.home, agent_home, args, None).await;
    assert_success(&plain);
    let out = String::from_utf8_lossy(&plain.stdout);
    assert!(
        out.contains(needle) && out.contains("You are working in Open."),
        "{out}"
    );
    assert!(out.find(needle).unwrap() < out.find("You are working in Open.").unwrap());
    let json_args: Vec<_> = args.iter().copied().chain(["--json"]).collect();
    let json_out = run_in_home(&fake.home, agent_home, &json_args, None).await;
    assert!(
        stdout_json_lines(&json_out)[json_idx]["space_context"]["text"]
            .as_str()
            .unwrap()
            .contains("You are working in Open.")
    );
}

#[tokio::test]
async fn agent_cli_renders_notice_once_on_empty_list_and_waiting_receipt() {
    let fake = FakeServer::start().await;
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let gated = "gated";
    let notice = "R-1's words were removed by the server's operator. Withdraw R-1 and ask again.";
    let rev1 = Uuid::now_v7().to_string();
    mount_notice_routes(&fake, &ns_path, gated, notice).await;

    let agent_home = fake.home.directory.path().join("a1");
    fake.seed_credentials(&agent_home);
    assert_empty_list_notice(&fake, &agent_home, gated, notice).await;
    assert_waiting_receipt_notice(&fake, &agent_home, (gated, &rev1), notice).await;
}

async fn mount_notice_routes(fake: &FakeServer, ns_path: &str, gated: &str, notice: &str) {
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{gated}"),
        200,
        space_record(
            &Uuid::now_v7().to_string(),
            gated,
            "Gated",
            &fake.namespace_id,
        ),
    )
    .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{gated}/knowledge"),
        200,
        json!({
            "items": [],
            "next_cursor": null,
            "session_start": {"text": "You are working in Gated."},
            "notice": notice,
        }),
    )
    .await;
    let req_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "POST",
        &format!("{ns_path}/spaces/{gated}/personal-context/proposals"),
        202,
        json!({
            "outcome": "waiting",
            "waiting_on": "Team lead",
            "destination": format!("{}/requests/{req_id}", fake.url),
            "request_id": req_id,
            "notice": notice,
        }),
    )
    .await;
}

async fn assert_empty_list_notice(fake: &FakeServer, agent_home: &Path, gated: &str, notice: &str) {
    let list_human = run_in_home(
        &fake.home,
        agent_home,
        &["knowledge", "list", "--space", gated],
        None,
    )
    .await;
    assert_success(&list_human);
    let list_text = String::from_utf8_lossy(&list_human.stdout);
    assert_eq!(list_text.matches(notice).count(), 1, "{list_text}");
    assert!(
        list_text.contains("You are working in Gated."),
        "{list_text}"
    );

    let list_json = run_in_home(
        &fake.home,
        agent_home,
        &["knowledge", "list", "--space", gated, "--json"],
        None,
    )
    .await;
    assert_success(&list_json);
    let list_lines = stdout_json_lines(&list_json);
    assert_eq!(list_lines.len(), 2, "{list_lines:?}");
    assert_eq!(list_lines[0], json!({"notice": notice}));
    assert_eq!(
        list_lines[1]["session_start"]["text"],
        "You are working in Gated."
    );
}

async fn assert_waiting_receipt_notice(
    fake: &FakeServer,
    agent_home: &Path,
    (gated, rev1): (&str, &str),
    notice: &str,
) {
    let waiting_human = run_in_home(
        &fake.home,
        agent_home,
        &[
            "context",
            "propose",
            "--space",
            gated,
            "--revision",
            rev1,
            "--text",
            "Idea",
        ],
        None,
    )
    .await;
    assert_eq!(waiting_human.status.code(), Some(5));
    let waiting_text = String::from_utf8_lossy(&waiting_human.stdout);
    assert_eq!(waiting_text.matches(notice).count(), 1, "{waiting_text}");
    assert!(
        waiting_text.contains("Waiting on: Team lead"),
        "{waiting_text}"
    );

    let waiting_json = run_in_home(
        &fake.home,
        agent_home,
        &[
            "context",
            "propose",
            "--space",
            gated,
            "--revision",
            rev1,
            "--text",
            "Idea",
            "--json",
        ],
        None,
    )
    .await;
    assert_eq!(waiting_json.status.code(), Some(5));
    assert_eq!(body(&waiting_json)["notice"], notice);
}

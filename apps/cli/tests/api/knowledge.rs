use std::io::Write;
use std::process::Output;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{body_json, body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, PersonAttachKind, Server, WAIT, api, assert_cancelled, assert_foreign_knowledge_id,
    assert_json_error, assert_person_upload_resumes, assert_secret_refused, assert_success, body,
    create, create_entry, knowledge_context, knowledge_key, large_bytes, list_items,
    mount_upload_step, output_args, piped_yes, refresh_fake_limit, show_entry, terminal,
    without_health_fields, write_secret_file, write_test_file,
};

#[tokio::test]
async fn knowledge_write_then_show_prints_content() {
    let settings = json!({"release": {"personal_spaces": true}});
    let server = Server::signed_in_with(settings).await;
    let space = create(&server, "Team").await;
    let content = "# Guide\n\t**source**\r\n\u{1b}[31m\u{7}\u{200f}";
    let summary = "Summary\n\t\u{1b}[31m\u{200f}";
    let entry = create_entry(&server, &space, "guide.md", summary, content).await;
    assert_eq!(entry["key"], knowledge_key(1));
    assert_eq!(entry["version"], 1);
    assert_eq!(entry["kind"], "content");
    assert_eq!(entry["summary"], summary);
    assert_eq!(entry["content"], content);
    let provenance = &entry["provenance"];
    assert_eq!(provenance["written_by"]["person"]["name"], server.username);
    assert!(provenance["at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(
        without_health_fields(show_entry(&server, &space, entry["id"].as_str().unwrap()).await),
        entry
    );
    let shown = server
        .run(&["knowledge", "show", &knowledge_key(1), "--space", &space])
        .await;
    assert_success(&shown);
    assert!(shown.stderr.is_empty());
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(text.contains("Summary: Summary\\n\\t\\u{1b}[31m\\u{200f}\n"));
    assert!(text.contains("Content: # Guide\n\t**source**\\r\n\\u{1b}[31m\\u{7}\\u{200f}\n"));
    assert!(!text.contains(['\u{1b}', '\r', '\u{7}', '\u{200f}', '\0']));
    let created = server
        .run(&[
            "knowledge",
            "write",
            "second.md",
            "--space",
            &space,
            "--summary",
            "Second",
            "--content",
            "# Source\n\ttext",
        ])
        .await;
    assert_success(&created);
    assert!(
        String::from_utf8(created.stdout)
            .unwrap()
            .contains("Content: # Source\n\ttext\n")
    );
    assert_foreign_knowledge_id(&server, &space).await;
}

#[tokio::test]
async fn knowledge_remove_cancels_without_yes() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/knowledge/K-1"),
        200,
        json!({"id": Uuid::now_v7(), "key": "K-1", "path": "human", "version": 1, "summary": "Keep until confirmed", "content": "Content"}),
    )
    .await;
    Mock::given(method("DELETE"))
        .and(path(format!("{ns_path}/spaces/{space}/knowledge/K-1")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .expect(2)
        .mount(&fake.server)
        .await;

    for mode in ["human", "json"] {
        let base = [
            "knowledge",
            "remove",
            "K-1",
            "--space",
            space,
            "--version",
            "1",
        ];
        for output in [
            fake.run(&output_args(mode, &base)).await,
            piped_yes(&fake.home, &output_args(mode, &base)).await,
        ] {
            assert_cancelled(&output, mode);
        }
        let confirmed = [
            "knowledge",
            "remove",
            "K-1",
            "--space",
            space,
            "--version",
            "1",
            "--yes",
        ];
        assert_success(&fake.run(&output_args(mode, &confirmed)).await);
    }
}

#[tokio::test]
async fn knowledge_approve_applies_edits_to_a_reviewed_proposal() {
    let fake = FakeServer::start().await;
    let space = "team";
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let prop_id = Uuid::now_v7().to_string();
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/knowledge/proposals"),
        200,
        json!({
            "items": [{
                "request": {"key": "R-1"},
                "proposals": [{"id": prop_id, "change": {"hash": "hash-1"}}],
            }],
            "next_cursor": null,
        }),
    )
    .await;
    Mock::given(method("POST"))
        .and(path(format!(
            "{ns_path}/spaces/{space}/knowledge/proposals/{prop_id}/approve"
        )))
        .and(body_partial_json(
            json!({"edit": {"content": "Deployment checklist"}, "hash": "hash-1"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"outcome": "done"})))
        .expect(1)
        .mount(&fake.server)
        .await;

    let batch = fake
        .run(&[
            "knowledge",
            "proposals",
            "--space",
            space,
            "--batch",
            "R-1",
            "--json",
        ])
        .await;
    assert_success(&batch);
    let groups = list_items(&batch);
    assert_eq!(groups[0]["request"]["key"], "R-1");
    let proposal = &groups[0]["proposals"][0];
    let id = proposal["id"].as_str().unwrap();
    let hash = proposal["change"]["hash"].as_str().unwrap();
    assert_success(
        &fake
            .run(&[
                "knowledge",
                "approve",
                id,
                "--space",
                space,
                "--hash",
                hash,
                "--content",
                "Deployment checklist",
            ])
            .await,
    );
}

#[tokio::test]
async fn knowledge_erase_returns_not_found_when_previewed_entry_is_replaced() {
    let fake = FakeServer::start().await;
    let new_id = mount_replaced_knowledge_erase(&fake, "team").await;

    let (mut child, mut input) = terminal(
        &fake.home,
        &["--json", "knowledge", "erase", "Guide", "--space", "team"],
    );
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut preview = String::new();
    let mut prompt = Vec::new();
    timeout(WAIT, async {
        stderr.read_line(&mut preview).await.unwrap();
        stderr.read_until(b':', &mut prompt).await.unwrap();
    })
    .await
    .expect("knowledge erase did not show its confirmation prompt");
    assert!(preview.contains("can't be recalled"), "{preview}");
    assert_eq!(prompt, b"Type the entry's name to erase it:");

    input.write_all(b"Guide\n").unwrap();

    let mut output = timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    stderr.read_to_end(&mut output.stderr).await.unwrap();
    assert_json_error(&output, 4, "not_found.generic");
    assert_eq!(
        body(
            &fake
                .run(&["knowledge", "show", "Guide", "--space", "team", "--json"])
                .await
        )["id"],
        new_id
    );
}

#[tokio::test]
async fn knowledge_attach_sends_file_to_shown_version() {
    let fake = FakeServer::start().await;
    let entry_id = Uuid::now_v7();
    let route = mount_entry_with_files(&fake, entry_id, json!([])).await;
    let attach = format!("{route}/{entry_id}/attach");
    Mock::given(method("POST"))
        .and(path(&attach))
        .and(body_partial_json(
            json!({"name": "evidence.txt", "content": "aGVsbG8=", "version": 2}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": 3})))
        .expect(1)
        .mount(&fake.server)
        .await;
    let small = write_test_file(fake.home.directory.path(), "evidence.txt", b"hello");
    let args = ["knowledge", "attach", "Guide", &small, "--space", "team"];
    assert_success(&fake.run(&args).await);

    refresh_fake_limit(&fake, "inline_upload", json!("16B")).await;
    mount_entry_with_files(&fake, entry_id, json!([])).await;
    let deck = write_test_file(fake.home.directory.path(), "deck.bin", &[b'x'; 32]);
    let up = assert_multipart_proposal(&fake, &attach, &deck).await;
    assert_attach_refusals(&fake, &attach, &deck, &up).await;
}

async fn assert_multipart_proposal(fake: &FakeServer, attach: &str, deck: &str) -> String {
    let ns = api(&format!("/namespaces/{}", fake.namespace_id));
    let up = format!("/api{ns}/spaces/team/files/{}/upload", Uuid::now_v7());
    let sid = Uuid::now_v7().to_string();
    let url = format!("{}{up}?store={sid}", fake.url);
    let store = json!({"id": sid, "declared_size": 32, "received": 0, "upload": url});
    let prop = json!({"file": {"id": Uuid::now_v7(), "name": "deck.bin"}, "requests": [{"id": Uuid::now_v7(), "key": "R-1", "kind": "knowledge_edit", "status": "pending", "url": format!("{}/r/prop", fake.url)}]});
    Mock::given(method("POST"))
        .and(path(attach))
        .and(body_partial_json(
            json!({"name": "deck.bin", "size": 32, "version": 2}),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(store))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    mount_upload_step(
        fake,
        (&up, &sid),
        ("offset", "0"),
        (200, json!({"received": 32})),
        false,
    )
    .await;
    mount_upload_step(
        fake,
        (&up, &sid),
        ("sent", "32"),
        (201, prop.clone()),
        false,
    )
    .await;
    let args = [
        "knowledge",
        "attach",
        "Guide",
        deck,
        "--space",
        "team",
        "--json",
    ];
    let out = fake.run(&args).await;
    assert_success(&out);
    assert_eq!(body(&out), prop);
    let reqs = fake.server.received_requests().await.unwrap_or_default();
    let start_body = reqs
        .iter()
        .find(|r| r.url.path() == attach)
        .and_then(|r| serde_json::from_slice::<Value>(&r.body).ok());
    assert!(
        start_body
            .as_ref()
            .is_some_and(|b| b.get("content").is_none())
    );
    up
}

async fn assert_attach_refusals(fake: &FakeServer, attach: &str, deck: &str, up: &str) {
    let too_big = json!({"code": "file.too_large", "status": 413, "exit_code": 2, "detail": "Too big for server."});
    Mock::given(method("POST"))
        .and(path(attach))
        .respond_with(ResponseTemplate::new(413).set_body_json(too_big))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    let human = fake
        .run(&["knowledge", "attach", "Guide", deck, "--space", "team"])
        .await;
    assert_eq!(human.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&human.stderr).contains("Too big for server."));

    let sid = Uuid::now_v7().to_string();
    let store = json!({"id": sid, "declared_size": 32, "received": 0, "upload": format!("{}{up}?store={sid}", fake.url)});
    Mock::given(method("POST"))
        .and(path(attach))
        .respond_with(ResponseTemplate::new(201).set_body_json(store))
        .mount(&fake.server)
        .await;
    let bad_part = json!({"code": "file.larger_than_declared", "status": 422, "exit_code": 2, "detail": "Part exceeded."});
    mount_upload_step(fake, (up, &sid), ("offset", "0"), (422, bad_part), false).await;
    let err = fake
        .run(&[
            "knowledge",
            "attach",
            "Guide",
            deck,
            "--space",
            "team",
            "--json",
        ])
        .await;
    assert_json_error(&err, 2, "file.larger_than_declared");
    let reqs = fake.server.received_requests().await.unwrap_or_default();
    assert!(!reqs.is_empty());
    assert!(!reqs.iter().any(|r| {
        r.url.path() == up
            && r.url
                .query()
                .is_some_and(|q| q.contains("sent=") && q.contains(&sid))
    }));
}

#[tokio::test]
async fn knowledge_attach_resumes_with_same_key_and_original_version() {
    assert_person_upload_resumes(PersonAttachKind::KnowledgeAttach).await;
}

#[tokio::test]
async fn knowledge_attach_with_secret_file_leaves_version_unchanged() {
    let (server, space) = knowledge_context().await;
    let before = create_entry(&server, &space, "guide.md", "Summary", "Content").await;
    let secret = write_secret_file(server.cli_home.directory.path());
    let key = knowledge_key(1);
    assert_secret_refused(
        &server,
        &space,
        &[
            "knowledge",
            "attach",
            &key,
            &secret,
            "--space",
            &space,
            "--json",
        ],
    )
    .await;
    let after = show_entry(&server, &space, &key).await;
    assert_eq!(
        (&after["version"], &after["files"]),
        (&before["version"], &before["files"])
    );
}

#[tokio::test]
async fn knowledge_attach_uploads_large_file_as_person() {
    let (server, space) = knowledge_context().await;
    create_entry(&server, &space, "guide.md", "Summary", "Content").await;
    let deck = write_test_file(
        server.cli_home.directory.path(),
        "deck.bin",
        &large_bytes(9 * 1024 * 1024),
    );
    let key = knowledge_key(1);
    let attached = server
        .run(&[
            "knowledge",
            "attach",
            &key,
            &deck,
            "--space",
            &space,
            "--json",
        ])
        .await;
    assert_success(&attached);
    let attached_json = body(&attached);
    assert!(attached_json.get("upload").is_none(), "{attached_json}");
    assert_eq!(
        (&attached_json["version"], &attached_json["file"]["name"]),
        (&json!(2), &json!("deck.bin"))
    );

    let shown = server
        .run(&["knowledge", "show", &key, "--space", &space])
        .await;
    assert_success(&shown);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(
        text.contains("Version: 2\n") && text.contains("deck.bin ("),
        "{text}"
    );
}

#[tokio::test]
async fn knowledge_show_prints_file_name_and_id() {
    let fake = FakeServer::start().await;
    let file_id = Uuid::now_v7();
    let files = json!([{"id": file_id, "name": "evidence.txt"}]);
    mount_entry_with_files(&fake, Uuid::now_v7(), files).await;

    let output = fake
        .run(&["knowledge", "show", "Guide", "--space", "team"])
        .await;

    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains(&format!("evidence.txt ({file_id})")),
        "{text}"
    );
}

#[tokio::test]
async fn file_show_prints_entry_file_is_attached_to() {
    let fake = FakeServer::start().await;
    let file_id = Uuid::now_v7().to_string();
    let route = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/team/files/{file_id}",
            fake.namespace_id
        ))
    );
    let attached =
        json!({"entry": {"key": "K-1", "path": "Guide"}, "attached_by": {"name": "Ada"}});
    let body = json!({"id": file_id, "name": "evidence.txt", "attached_to": attached});
    fake.mount_json("GET", &route, 200, body).await;

    let output = fake
        .run(&["file", "show", &file_id, "--space", "team"])
        .await;

    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Attached to: K-1 · Guide"), "{text}");
}

#[tokio::test]
async fn knowledge_edit_removes_file_by_name() {
    let fake = FakeServer::start().await;
    let (removed, kept) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let files = json!([{"id": removed, "name": "evidence.txt"}, {"id": kept, "name": "notes.txt"}]);
    mount_file_removal(&fake, files, &kept).await;

    let output = remove_file(&fake, "evidence.txt").await;

    assert_success(&output);
}

#[tokio::test]
async fn knowledge_edit_removes_file_by_id_when_another_file_is_named_like_it() {
    let fake = FakeServer::start().await;
    let (removed, kept) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let files = json!([{"id": removed, "name": "evidence.txt"}, {"id": kept, "name": removed}]);
    mount_file_removal(&fake, files, &kept).await;

    let output = remove_file(&fake, &removed).await;

    assert_success(&output);
}

#[tokio::test]
async fn knowledge_edit_refuses_removal_of_file_entry_does_not_have() {
    let fake = FakeServer::start().await;
    mount_entry_with_files(&fake, Uuid::now_v7(), json!([])).await;

    let output = remove_file(&fake, "evidence.txt").await;

    assert_eq!(output.status.code(), Some(2));
}

async fn mount_entry_with_files(fake: &FakeServer, entry_id: Uuid, files: Value) -> String {
    let route = format!(
        "/api{}",
        api(&format!(
            "/namespaces/{}/spaces/team/knowledge",
            fake.namespace_id
        ))
    );
    let body = json!({"id": entry_id, "key": "K-1", "path": "Guide", "version": 2, "files": files});
    fake.mount_json("GET", &format!("{route}/Guide"), 200, body)
        .await;
    route
}

/// Expects one edit that keeps only the file `kept`.
async fn mount_file_removal(fake: &FakeServer, files: Value, kept: &str) {
    let route = mount_entry_with_files(fake, Uuid::now_v7(), files).await;
    Mock::given(method("PATCH"))
        .and(path(format!("{route}/Guide")))
        .and(body_json(json!({"version": 2, "files": [kept]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": 3})))
        .expect(1)
        .mount(&fake.server)
        .await;
}

async fn remove_file(fake: &FakeServer, file: &str) -> Output {
    let arguments = [
        "knowledge",
        "edit",
        "Guide",
        "--space",
        "team",
        "--version",
        "2",
        "--remove-file",
        file,
    ];
    fake.run(&arguments).await
}

async fn mount_replaced_knowledge_erase(fake: &FakeServer, space: &str) -> String {
    let ns_path = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let space_id = Uuid::now_v7().to_string();
    let old_id = Uuid::now_v7().to_string();
    let new_id = Uuid::now_v7().to_string();
    Mock::given(method("GET"))
        .and(path(format!("{ns_path}/spaces/{space}/knowledge/Guide")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": old_id, "key": "K-1", "path": "Guide", "name": "Guide", "version": 1, "space": {"id": space_id},
        })))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    let history_path = format!("{ns_path}/spaces/{space_id}/knowledge/{old_id}/history");
    Mock::given(method("DELETE"))
        .and(path(&history_path))
        .and(body_json(json!({"confirm": false})))
        .respond_with(ResponseTemplate::new(422).set_body_json(
            json!({"code": "validation.failed", "preview": ["Erasing Guide can't be recalled."], "confirmation": "erase-tok"}),
        ))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&history_path))
        .and(body_json(json!({"confirm": true, "name": "Guide", "confirmation": "erase-tok"})))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."})))
        .mount(&fake.server)
        .await;
    fake.mount_json(
        "GET",
        &format!("{ns_path}/spaces/{space}/knowledge/Guide"),
        200,
        json!({"id": new_id, "key": "K-2", "path": "Guide", "name": "Guide", "version": 1, "space": {"id": space_id}}),
    )
    .await;
    new_id
}

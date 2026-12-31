use std::io::Write;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{
    FakeServer, Server, WAIT, api, assert_cancelled, assert_foreign_knowledge_id,
    assert_json_error, assert_success, body, create, create_entry, knowledge_key, list_items,
    output_args, piped_yes, show_entry, terminal, without_health_fields,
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
        .and(wiremock::matchers::body_partial_json(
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

async fn mount_replaced_knowledge_erase(fake: &FakeServer, space: &str) -> String {
    use wiremock::ResponseTemplate;
    use wiremock::matchers::body_json;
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
            json!({"code": "validation.failed", "preview": ["Erasing Guide can't be recalled."]}),
        ))
        .mount(&fake.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(&history_path))
        .and(body_json(json!({"confirm": true, "name": "Guide"})))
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

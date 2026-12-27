use std::sync::Arc;

use base64::{Engine, prelude::BASE64_STANDARD};
use lorebay_core::{AllowAll, file_location_owners, file_purge_functions};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
};
use reqwest::{Method, StatusCode};
use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};
use serde_json::{Value, json};

use super::helpers::{register, registration};
use crate::helpers::{
    Server, TEST_USERNAME, assert_problem, create_space, list_page, list_response, login,
    namespace_space_path, request,
};
use crate::tasks::helpers::{SPACE, append, create, setup, space_member};
use crate::tasks::{
    assert_outline_reset, outline_files, outline_has_object, read_settled_outline,
    wait_for_outline_changes,
};

#[tokio::test]
async fn space_files_keep_task_groups_and_filter_files_before_reading_details() {
    let (server, alice, agent) = setup().await;
    let second = create(&server, &agent, SPACE, "Older files").await;
    let first = create(&server, &agent, SPACE, "Newer files").await;
    let created = upload_record_files(&server, &agent, (&first, &second)).await;
    let incomplete = register(&server, &agent, &first, 1).await;
    let space = list_page(&server, &alice, &namespace_space_path(SPACE), &[]).await;
    assert_eq!(space["counts"]["files"], 7);
    assert_eq!(space["counts"]["tasks"], 2);
    let root = format!("{}/files", namespace_space_path(SPACE));
    let by_task = assert_file_groups(&server, (&alice, &agent), (&first, &second), &created).await;
    assert_file_details(&server, (&alice, &agent), &first, &created).await;
    assert_problem(
        request(
            &server,
            &alice,
            Method::GET,
            &format!("{root}/{}", incomplete["id"].as_str().unwrap()),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_file_visibility(&server, &alice, (&first, &by_task), &created[1]).await;
    let version = assert_version_changes(&server, (&alice, &agent), &first, &created[2]).await;
    assert_link_records(&server, (&alice, &agent), &first).await;
    assert_version_erasure(&server, &alice, &first, &version).await;
    server.stop().await;
}

async fn assert_version_changes(
    server: &Server,
    (alice, agent): (&Value, &Value),
    task: &Value,
    original: &Value,
) -> String {
    let outline = format!(
        "{}/tasks/{}/outline",
        namespace_space_path(SPACE),
        task["key"].as_str().unwrap()
    );
    let before = read_settled_outline(server, alice, &outline).await;
    let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({
        "name":"notes.md", "size":21, "description":"Updated notes", "content":"Revised<!--draft--> x", "encoding":"utf-8"
    })).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let saved: Value = response.json().await.unwrap();
    assert_eq!(saved["id"], original["id"]);
    let root = format!("{}/files", namespace_space_path(SPACE));
    let path = format!("{root}/{}%2Fnotes.md", task["key"].as_str().unwrap());
    let latest = list_page(server, alice, &path, &[]).await;
    let version = list_page(server, alice, &path, &[("v", "1")]).await;
    assert_eq!(latest["text"], "Revised x");
    assert_eq!(latest["hidden_runs"], 1);
    assert_eq!(version["text"], "x");
    assert_eq!(version["hash"], original["hash"]);
    assert_eq!(version["versions"], latest["versions"]);
    assert_eq!(version["versions"][0]["hash"], saved["hash"]);
    let checkpoint = append(server, agent, task, "Uploaded revised notes").await;
    let changed = wait_for_outline_changes(
        server,
        alice,
        (&outline, before["revision"].as_str().unwrap()),
        "the checkpoint after the new file version",
        |page| outline_has_object(page, &checkpoint["checkpoint"]["id"]),
    )
    .await;
    let version_id = version["versions"][0]["id"].as_str().unwrap();
    let row = &outline_files([&changed])[version_id]["record"];
    assert_eq!(row["id"], original["id"]);
    assert_eq!(row["version"], 2);
    assert_invalid_version_queries(server, alice, &path).await;
    let fresh = list_page(server, alice, &outline, &[]).await;
    assert_eq!(outline_files([&before, &changed]), outline_files([&fresh]));
    version_id.to_owned()
}

async fn assert_version_erasure(server: &Server, alice: &Value, task: &Value, erased_id: &str) {
    let space = namespace_space_path(SPACE);
    let key = task["key"].as_str().unwrap();
    let outline = format!("{space}/tasks/{key}/outline");
    let fresh = read_settled_outline(server, alice, &outline).await;
    erase_version(server, erased_id).await;
    assert_outline_reset(
        server,
        alice,
        &outline,
        &[("since", fresh["revision"].as_str().unwrap())],
    )
    .await;
    let clean = list_page(server, alice, &outline, &[]).await;
    assert!(!clean.to_string().contains(erased_id));
    let path = format!("{space}/files/{key}%2Fnotes.md");
    let erased = list_page(server, alice, &path, &[("v", "2")]).await;
    assert_eq!(erased["number"], 2);
    assert!(
        erased["tombstone"]
            .as_str()
            .unwrap()
            .starts_with("v2 deleted · ")
    );
    assert_eq!(erased["tombstone_code"], "file_gone.deleted");
    assert_eq!(erased["tombstone_values"]["version"], 2);
    assert!(erased["tombstone_values"]["at"].is_string());
    assert_eq!(erased["tombstone_values"].as_object().unwrap().len(), 2);
    assert_eq!(
        list_page(server, alice, &path, &[("v", "1")]).await["versions"][0],
        erased
    );
    let bytes = list_response(&format!("{path}/content"), server, alice, &[("v", "1")]).await;
    assert_eq!(bytes.status(), StatusCode::OK);
    assert_eq!(bytes.bytes().await.unwrap(), "x");
}

async fn assert_invalid_version_queries(server: &Server, alice: &Value, path: &str) {
    for unknown in [
        "0",
        "01",
        "+1",
        "0x1",
        "1.0",
        "9223372036854775808",
        "9223372036854775807",
    ] {
        assert_problem(
            list_response(path, server, alice, &[("v", unknown)]).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
}

pub(crate) async fn erase_version(server: &Server, id: &str) {
    let db = server.open_database().await;
    // SQLite fails a read transaction's upgrade to a write at once, with no busy wait, while the server writes.
    let tx = db
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let registry = ErasureRegistry::new(
        file_purge_functions(
            Arc::new(AllowAll),
            lorebay_core::EventLog::new(vec![], lorebay_core::EventWake::default()),
            &lorebay_core::Settings::default(),
        ),
        file_location_owners(),
    )
    .unwrap();
    erase(
        &tx,
        &registry,
        &[Erasure {
            scope: Scope {
                kind: ScopeKind::Version,
                id: id.parse().unwrap(),
            },
            tenant_id: None,
            space_id: None,
            cause: ErasureCause::Deletion,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn assert_link_records(server: &Server, (alice, agent): (&Value, &Value), first: &Value) {
    let task_id = first["task_id"].as_str().unwrap();
    let link_path = format!("{}/tasks/{task_id}/link", namespace_space_path(SPACE));
    let address = "https://example.com/pr/42";
    let live_link = post_link_updates(server, agent, &link_path, address).await;
    assert_link_record_reads(server, alice, first, &live_link, address).await;
    for bad in ["javascript:alert(1)", "https://user:secret12@example.com/p"] {
        let problem = assert_problem(
            request(
                server,
                agent,
                Method::POST,
                &link_path,
                json!({"address": bad}),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "address");
    }
}

async fn post_link_updates(
    server: &Server,
    agent: &Value,
    link_path: &str,
    address: &str,
) -> Value {
    let created_link = post_initial_link(server, agent, link_path, address).await;
    let updated_res = request(
        server,
        agent,
        Method::POST,
        link_path,
        json!({
            "address": address,
            "title": "PR 42",
            "version": "abc1234",
            "role": "produced",
            "audience": {"kind": "space"}
        }),
    )
    .await;
    assert_eq!(updated_res.status(), StatusCode::OK);
    let updated_link = updated_res.json::<Value>().await.unwrap();
    assert_eq!(updated_link["id"], created_link["id"]);
    assert_eq!(updated_link["key"], created_link["key"]);
    assert_eq!(updated_link["created_at"], created_link["created_at"]);
    assert!(updated_link.get("version_prompt").is_none());
    assert_eq!(
        updated_link["omitted"],
        json!(["source", "source_kind", "summary", "status", "status_at"])
    );
    let live_res = request(
        server,
        agent,
        Method::POST,
        link_path,
        json!({"address": address, "version": "live"}),
    )
    .await;
    assert_eq!(live_res.status(), StatusCode::OK);
    let live_link = live_res.json::<Value>().await.unwrap();
    assert_eq!(live_link["link"]["version"], "live");
    assert!(live_link.get("version_prompt").is_none());
    live_link
}

async fn post_initial_link(
    server: &Server,
    agent: &Value,
    link_path: &str,
    address: &str,
) -> Value {
    let first_res = request(
        server,
        agent,
        Method::POST,
        link_path,
        json!({"address": address}),
    )
    .await;
    assert_eq!(first_res.status(), StatusCode::CREATED);
    let created_link = first_res.json::<Value>().await.unwrap();
    assert_eq!(created_link["outcome"], "done");
    assert_eq!(created_link["link"]["address"], address);
    assert_eq!(
        created_link["omitted"],
        json!([
            "source",
            "source_kind",
            "title",
            "summary",
            "role",
            "version",
            "status",
            "status_at",
            "audience"
        ])
    );
    assert!(created_link["version_prompt"].is_string());
    assert!(created_link.get("size").is_none());
    assert!(created_link.get("scanned").is_none());
    assert!(created_link.get("file_name").is_none());
    created_link
}

async fn assert_link_record_reads(
    server: &Server,
    alice: &Value,
    first: &Value,
    live_link: &Value,
    address: &str,
) {
    let task_id = first["task_id"].as_str().unwrap();
    let root = format!("{}/files", namespace_space_path(SPACE));
    let by_task = list_page(
        server,
        alice,
        &root,
        &[("task", first["key"].as_str().unwrap())],
    )
    .await;
    let task_files = by_task["items"][0]["files"].as_array().unwrap();
    assert_eq!(task_files.len(), 7);
    let listed_link = task_files
        .iter()
        .find(|file| file["id"] == live_link["id"])
        .unwrap();
    assert_eq!(listed_link["kind"], "link");
    assert_eq!(listed_link["link"]["address"], address);
    assert!(listed_link.get("size").is_none());
    assert!(listed_link.get("scanned").is_none());
    let by_name = list_page(
        server,
        alice,
        &root,
        &[(
            "name",
            &format!("{}/{address}", first["key"].as_str().unwrap()),
        )],
    )
    .await;
    assert_eq!(by_name["items"][0]["files"].as_array().unwrap().len(), 1);
    let detail = list_page(
        server,
        alice,
        &format!("{root}/{}", live_link["id"].as_str().unwrap()),
        &[],
    )
    .await;
    assert_eq!(detail["kind"], "link");
    assert_eq!(detail["link"]["address"], address);
    assert_eq!(detail["agent_sponsor"]["name"], TEST_USERNAME);
    assert_link_task_and_content(server, alice, &root, task_id, live_link).await;
}

async fn assert_link_task_and_content(
    server: &Server,
    alice: &Value,
    root: &str,
    task_id: &str,
    live_link: &Value,
) {
    let task_read = list_page(
        server,
        alice,
        &format!("{}/tasks/{task_id}", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    assert_eq!(task_read["files"].as_array().unwrap().len(), 7);
    assert_problem(
        request(
            server,
            alice,
            Method::GET,
            &format!("{root}/{}/content", live_link["id"].as_str().unwrap()),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn upload_record_files(
    server: &Server,
    agent: &Value,
    (first, second): (&Value, &Value),
) -> Vec<Value> {
    let mut created = Vec::new();
    for (task, names) in [
        (second, vec!["deck.pptx"]),
        (
            first,
            vec![
                "deck.pptx",
                "notes.md",
                "handout.pdf",
                "plain.txt",
                "unknown.bin",
                "LICENSE",
            ],
        ),
    ] {
        for name in names {
            let bytes = if name == "handout.pdf" {
                include_bytes!("../../../../../../libs/rust/core/tests/fixtures/clean.pdf")
                    .as_slice()
            } else {
                b"x"
            };
            let response = registration(server, agent, SPACE, task["task_id"].as_str().unwrap(), json!({"name":name,"size":bytes.len(),"description":"Shared file","content":BASE64_STANDARD.encode(bytes),"encoding":"base64"})).await;
            assert_eq!(response.status(), StatusCode::CREATED);
            let file = response.json::<Value>().await.unwrap();
            assert_eq!(
                file["scanned"],
                matches!(name, "notes.md" | "handout.pdf" | "plain.txt")
            );
            created.push(file);
        }
    }
    created
}

async fn assert_file_groups(
    server: &Server,
    (alice, agent): (&Value, &Value),
    (first, second): (&Value, &Value),
    created: &[Value],
) -> Value {
    let root = format!("{}/files", namespace_space_path(SPACE));
    let page = list_page(server, alice, &root, &[("limit", "1")]).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        page["items"][0]["task"],
        json!({"task_id":first["task_id"],"key":first["key"],"short_link":first["short_link"],"title":"Newer files"})
    );
    assert_eq!(page["items"][0]["files"].as_array().unwrap().len(), 6);
    let next = list_page(
        server,
        alice,
        &root,
        &[
            ("cursor", page["next_cursor"].as_str().unwrap()),
            ("limit", "1"),
        ],
    )
    .await;
    assert_eq!(next["items"][0]["task"]["task_id"], second["task_id"]);
    assert_eq!(next["items"][0]["files"].as_array().unwrap().len(), 1);
    assert_eq!(next["next_cursor"], Value::Null);
    let name = format!("{}/deck.pptx", first["key"].as_str().unwrap());
    let filtered = list_page(server, alice, &root, &[("name", &name)]).await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["files"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["files"][0]["id"], created[1]["id"]);
    let by_task = list_page(
        server,
        agent,
        &root,
        &[("task", first["key"].as_str().unwrap())],
    )
    .await;
    assert_eq!(by_task["items"][0]["files"].as_array().unwrap().len(), 6);
    assert_eq!(
        list_page(
            server,
            alice,
            &root,
            &[("task", first["task_id"].as_str().unwrap())],
        )
        .await,
        by_task
    );
    assert_file_filter_refusals(server, alice, &root).await;
    by_task
}

async fn assert_file_filter_refusals(server: &Server, alice: &Value, root: &str) {
    for (query, field) in [
        ([("name", "T-1/report\0.txt")], "name"),
        ([("name", "invalid")], "name"),
        ([("name", "T-1/")], "name"),
        ([("task", "invalid")], "task"),
        ([("cursor", "invalid")], "cursor"),
        ([("limit", "0")], "limit"),
        ([("limit", "101")], "limit"),
    ] {
        let problem = assert_problem(
            list_response(root, server, alice, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field, "{query:?}");
    }
}

async fn assert_file_details(
    server: &Server,
    (alice, agent): (&Value, &Value),
    first: &Value,
    created: &[Value],
) {
    let root = format!("{}/files", namespace_space_path(SPACE));
    for (file, kind) in
        created
            .iter()
            .skip(1)
            .zip(["slides", "markdown", "pdf", "plain_text", "other", "other"])
    {
        let detail = list_page(
            server,
            alice,
            &format!("{root}/{}", file["id"].as_str().unwrap()),
            &[],
        )
        .await;
        assert_eq!(detail["id"], file["id"]);
        assert_eq!(detail["key"], file["key"]);
        assert_eq!(detail["title"], file["name"]);
        assert_eq!(
            detail["name"],
            format!(
                "{}/{}",
                first["key"].as_str().unwrap(),
                file["name"].as_str().unwrap()
            )
        );
        assert_eq!(detail["kind"], kind);
        assert_eq!(detail["task"]["task_id"], first["task_id"]);
        assert_eq!(detail["space"]["slug"], SPACE);
        assert_eq!(detail.get("attached_to"), Some(&Value::Null));
        assert_eq!(detail["size"], file["size"]);
        assert_eq!(detail["summary"], "Shared file");
        assert_eq!(
            list_page(
                server,
                agent,
                &format!("{root}/{}", file["key"].as_str().unwrap()),
                &[]
            )
            .await,
            detail
        );
    }
}

async fn assert_file_visibility(
    server: &Server,
    alice: &Value,
    (first, by_task): (&Value, &Value),
    file: &Value,
) {
    let root = format!("{}/files", namespace_space_path(SPACE));
    space_member(server, alice, Method::POST, "viewer").await;
    let viewer = login(server, "bob").await;
    let mut viewer_by_task = by_task.clone();
    for item in viewer_by_task["items"].as_array_mut().unwrap() {
        for file in item["files"].as_array_mut().unwrap() {
            file["agent_name"] = json!("alice's Research agent");
        }
    }
    assert_eq!(
        list_page(
            server,
            &viewer,
            &root,
            &[("task", first["key"].as_str().unwrap())]
        )
        .await,
        viewer_by_task
    );
    assert_eq!(
        list_page(
            server,
            &viewer,
            &format!("{root}/{}", file["key"].as_str().unwrap()),
            &[]
        )
        .await["id"],
        file["id"]
    );
    create_space(server, alice, "Private").await;
    assert_problem(
        request(
            server,
            alice,
            Method::GET,
            &format!(
                "{}/files/{}",
                namespace_space_path("private"),
                file["id"].as_str().unwrap()
            ),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let content = request(
        server,
        alice,
        Method::GET,
        &format!("{root}/{}/content", file["key"].as_str().unwrap()),
        Value::Null,
    )
    .await;
    assert_eq!(content.status(), StatusCode::OK);
    assert_eq!(content.headers()["x-content-type-options"], "nosniff");
    assert_eq!(content.text().await.unwrap(), "x");
}

use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::agents::agent_files::records::erase_version;
use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, done_result, list_page,
    namespace_space_path, request, task_key,
};
use crate::idempotency::send;

use super::helpers::{SPACE, create, expire_claim, read, setup, tasks_path};

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "scenario covers accepted passages, each refusal, MCP readback and versioned content"
)]
async fn change_and_finish_keep_note_passages() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Review text passages").await;
    let faq = "# FAQ\r\nUsers: 25\r\nTeams: 3\n";
    let faq_file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", faq)).await;
    let chart_file =
        upload_deliverable(&server, &agent, &task, ("supporting", "chart.png", "PNG")).await;
    let faq_key = faq_file["key"].as_str().unwrap();
    let chart_key = chart_file["key"].as_str().unwrap();
    assert_eq!(faq_key, "F-1");
    assert_eq!(chart_key, "F-2");

    let note_one = json!({
        "kind": "note",
        "text": "Check the user count",
        "passage": {
            "file": faq_key,
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        }
    });
    let note_two = json!({
        "kind": "note",
        "text": "Check the team count",
        "passage": {
            "file": faq_key,
            "version": 1,
            "lines": {"start": 3, "end": 3},
            "quote": "Teams: 3"
        }
    });
    let note_three = json!({"kind": "note", "text": "Third note"});
    let draft = change(
        &server,
        &agent,
        &task,
        json!({
            "result": {
                "headline": "Draft headline",
                "open": [note_one, note_two, note_three]
            }
        }),
    )
    .await;
    let baseline = read(&server, &person, &task_key(1)).await;
    let outline_path = format!("{}/{}/outline", tasks_path(), task_key(1));
    let outline = list_page(&server, &person, &outline_path, &[]).await;
    assert_eq!(
        outline["header"]["draft"]["open"],
        baseline["result"]["open"]
    );

    for (code, sentence, passage) in [
        (
            "task.passage_not_deliverable",
            "Nothing was recorded. Note 1's passage names a file T-1 didn't store. Name one of T-1's own files.",
            json!({"file": "F-9", "version": 1, "lines": {"start": 1, "end": 1}, "quote": "x"}),
        ),
        (
            "task.passage_not_text",
            "Nothing was recorded. F-2 is an image, so note 1's passage can't name its lines. Say where to look in the note instead.",
            json!({"file": chart_key, "version": 1, "lines": {"start": 1, "end": 1}, "quote": "x"}),
        ),
        (
            "task.passage_version_mismatch",
            "Nothing was recorded. T-1's result has F-1 at v1, and note 1's passage names v2. Name lines of v1.",
            json!({"file": faq_key, "version": 2, "lines": {"start": 1, "end": 1}, "quote": "x"}),
        ),
        (
            "task.passage_out_of_range",
            "Nothing was recorded. F-1 v1 has 3 lines, and note 1's passage names line 4. Name lines from 1 to 3.",
            json!({"file": faq_key, "version": 1, "lines": {"start": 4, "end": 4}, "quote": "x"}),
        ),
    ] {
        let response = request(
            &server,
            &agent,
            Method::PATCH,
            &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
            json!({
                "result": {
                    "headline": "Changed headline",
                    "open": [{"kind": "note", "text": "Bad passage", "passage": passage}]
                }
            }),
        )
        .await;
        let problem = assert_problem(response, StatusCode::UNPROCESSABLE_ENTITY, code).await;
        assert_eq!(problem["detail"], sentence);
        assert_eq!(read(&server, &person, &task_key(1)).await, baseline);
    }

    let response = request(
        &server,
        &agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        json!({
            "result": {
                "headline": "Changed headline",
                "open": [{
                    "kind": "watch_for",
                    "text": "Watch the queue",
                    "if_happens": "Scale workers",
                    "passage": {
                        "file": faq_key,
                        "version": 1,
                        "lines": {"start": 1, "end": 1},
                        "quote": "# FAQ"
                    }
                }]
            }
        }),
    )
    .await;
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "result.open");
    assert_eq!(problem["errors"][0]["code"], "invalid");
    assert_eq!(
        problem["errors"][0]["detail"],
        "Send passage only on notes."
    );
    assert_eq!(read(&server, &person, &task_key(1)).await, baseline);
    assert_eq!(baseline["result_version"], draft["result_version"]);

    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Finished headline",
                "open": [
                    {
                        "kind": "note",
                        "text": "Check the user count",
                        "passage": {
                            "file": faq_file["id"],
                            "version": 1,
                            "lines": {"start": 2, "end": 2},
                            "quote": "Users: 25"
                        }
                    },
                    {
                        "kind": "note",
                        "text": "Check the team count",
                        "passage": {
                            "file": faq_file["id"],
                            "version": 1,
                            "lines": {"start": 3, "end": 3},
                            "quote": "Teams: 3"
                        }
                    },
                    {"kind": "note", "text": "Third note"}
                ]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"],
        json!({
            "file": {"id": faq_file["id"], "key": "F-1", "name": "T-1/faq.md", "short_link": faq_file["short_link"]},
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        })
    );
    assert_eq!(finished["result"]["open"][2]["passage"], Value::Null);

    let content_path = format!("{}/files/{faq_key}/content", namespace_space_path(SPACE));
    let response = request(
        &server,
        &person,
        Method::GET,
        &format!("{content_path}?v=1"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.bytes().await.unwrap().as_ref(), faq.as_bytes());
    assert_problem(
        request(
            &server,
            &person,
            Method::GET,
            &format!("{content_path}?v=2"),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_outline_passages(&server, &person, &outline_path, &faq_file, &finished).await;
    server.stop().await;
}

async fn assert_outline_passages(
    server: &Server,
    person: &Value,
    path: &str,
    file: &Value,
    finished: &Value,
) {
    let detail = list_page(
        server,
        person,
        &format!("{}/files/F-1", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    let version = &detail["versions"][0]["id"];
    let outline = list_page(server, person, path, &[]).await;
    let objects = outline["objects"].as_array().unwrap();
    let note = objects
        .iter()
        .find(|row| row["kind"] == "open_note" && row["record"]["text"] == "Check the user count")
        .unwrap();
    assert_eq!(
        note["record"]["passage"],
        finished["result"]["open"][0]["passage"]
    );
    let upload = objects.iter().find(|row| row["id"] == *version).unwrap();
    assert_eq!(upload["kind"], "file");
    assert_eq!(upload["record"]["id"], file["id"]);
    assert_eq!(upload["record"]["version"], 1);
    assert!(upload["record"]["text"].is_null());

    erase_version(server, version.as_str().unwrap()).await;
    let erased = list_page(server, person, path, &[]).await;
    let objects = erased["objects"].as_array().unwrap();
    assert!(!objects.iter().any(|row| row["id"] == *version));
    let note_after = objects.iter().find(|row| row["id"] == note["id"]).unwrap();
    assert_eq!(note_after["record"]["text"], note["record"]["text"]);
    assert!(note_after["record"]["passage"].is_null());
    assert!(!erased.to_string().contains("Users: 25"));
}

async fn upload_deliverable(
    server: &Server,
    agent: &Value,
    task: &Value,
    (role, name, content): (&str, &str, &str),
) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/upload",
            namespace_space_path(SPACE),
            task["task_id"].as_str().unwrap()
        ),
        json!({
            "name": name,
            "size": content.len(),
            "role": role,
            "description": format!("{role} artifact"),
            "content": content,
            "encoding": "utf-8"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

async fn change(server: &Server, agent: &Value, task: &Value, body: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    done_result(response.json::<Value>().await.unwrap())
}

#[tokio::test]
async fn finish_task_resolves_passage_from_file_and_quote() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Quote only passage").await;
    let content = "<!--note-->\r\nUsers: 25\r\nTeams: 3\n";
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", content)).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Quote resolved",
                "open": [{
                    "kind": "note",
                    "text": "Check the user count",
                    "passage": {"file": file["id"], "quote": "Users: 25"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"],
        json!({
            "file": {"id": file["id"], "key": "F-1", "name": "T-1/faq.md", "short_link": file["short_link"]},
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        })
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_refuses_missing_passage_quote_without_writing() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Missing quote").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\nb\n")).await;
    change(
        &server,
        &agent,
        &task,
        json!({"result": {"headline": "Baseline"}}),
    )
    .await;
    let baseline = read(&server, &person, &task_key(1)).await;
    let problem = call_error(
        &server,
        &agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Should not save",
                "open": [{
                    "kind": "note",
                    "text": "Missing",
                    "passage": {"file": file["id"], "quote": "absent"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.passage_quote_missing");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .ends_with(", or give version and lines.")
    );
    assert_eq!(read(&server, &person, &task_key(1)).await, baseline);
    server.stop().await;
}

#[tokio::test]
async fn change_task_refuses_ambiguous_passage_quote_without_writing() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Ambiguous quote").await;
    let file = upload_deliverable(
        &server,
        &agent,
        &task,
        ("requested", "dup.md", "repeat\nmiddle\nrepeat\n"),
    )
    .await;
    change(
        &server,
        &agent,
        &task,
        json!({"result": {"headline": "Baseline"}}),
    )
    .await;
    let baseline = read(&server, &person, &task_key(1)).await;
    let problem = call_error(
        &server,
        &agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Should not save",
                "open": [{
                    "kind": "note",
                    "text": "Ambiguous",
                    "passage": {"file": file["id"], "quote": "repeat"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.passage_ambiguous");
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("1, 3") && detail.ends_with(", or give version and lines."),
        "{detail}"
    );
    assert_eq!(read(&server, &person, &task_key(1)).await, baseline);
    server.stop().await;
}

#[tokio::test]
async fn change_task_accepts_same_line_repeated_quote() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Same line repeat").await;
    let file = upload_deliverable(
        &server,
        &agent,
        &task,
        ("requested", "dup.md", "ab ab\ncd\n"),
    )
    .await;
    let changed = change(
        &server,
        &agent,
        &task,
        json!({
            "result": {
                "headline": "Repeated on one line",
                "open": [{
                    "kind": "note",
                    "text": "Repeated on one line",
                    "passage": {"file": file["id"], "quote": "ab"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        changed["result"]["open"][0]["passage"]["lines"],
        json!({"start": 1, "end": 1})
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_resolves_same_quote_in_two_notes_to_same_line() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Shared quote").await;
    let file = upload_deliverable(
        &server,
        &agent,
        &task,
        ("requested", "shared.md", "intro\ntarget line\noutro\n"),
    )
    .await;
    let changed = change(
        &server,
        &agent,
        &task,
        json!({
            "result": {
                "headline": "Two notes one quote",
                "open": [
                    {
                        "kind": "note",
                        "text": "First",
                        "passage": {"file": file["id"], "quote": "target line"}
                    },
                    {
                        "kind": "note",
                        "text": "Second",
                        "passage": {"file": file["id"], "quote": "target line"}
                    }
                ]
            }
        }),
    )
    .await;
    let expected = json!({"start": 2, "end": 2});
    assert_eq!(changed["result"]["open"][0]["passage"]["lines"], expected);
    assert_eq!(changed["result"]["open"][1]["passage"]["lines"], expected);
    server.stop().await;
}

#[tokio::test]
async fn finish_task_validates_ending_before_passage_lookup() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Validate first").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    let problem = call_error(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "failed",
            "reason": "Stopped",
            "review": true,
            "result": {
                "headline": "Partial",
                "open": [{
                    "kind": "note",
                    "text": "Missing",
                    "passage": {"file": file["id"], "quote": "absent"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "validation.failed");
    server.stop().await;
}

#[tokio::test]
async fn change_task_refuses_null_passage_version_and_lines_over_web_api() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Null passage fields").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    for passage in [
        json!({"file": file["id"], "version": null, "quote": "a"}),
        json!({"file": file["id"], "lines": null, "quote": "a"}),
    ] {
        let response = request(
            &server,
            &agent,
            Method::PATCH,
            &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
            json!({"result": {"headline": "Draft", "open": [{"kind": "note", "text": "Bad", "passage": passage}]}}),
        )
        .await;
        assert_problem(response, StatusCode::BAD_REQUEST, "validation.malformed").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn finish_task_resolves_passage_quote_past_one_megabyte() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Large file quote").await;
    let mut content = "x".repeat(1_000_010);
    content.push_str("\nTail: 99\n");
    let file = upload_deliverable(&server, &agent, &task, ("requested", "big.txt", &content)).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Found past 1 MB",
                "open": [{
                    "kind": "note",
                    "text": "Tail value",
                    "passage": {"file": file["id"], "quote": "Tail: 99"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"]["lines"],
        json!({"start": 2, "end": 2})
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_in_archived_space_refuses_space_archived_before_not_holder() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Archived lookup").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    let other = authorize_for(&server, &person, "Other agent").await;
    let archive_key = Uuid::now_v7().to_string();
    let archive = send(
        &server,
        &person,
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/archive",
            &archive_key,
        ),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::OK);
    let problem = call_error(
        &server,
        &other,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Draft",
                "open": [{
                    "kind": "note",
                    "text": "Blocked",
                    "passage": {"file": file["id"], "quote": "a"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "space.archived");
    server.stop().await;
}

#[tokio::test]
async fn finish_task_refuses_overdue_claim_before_passage_lookup() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Overdue claim lookup").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    expire_claim(&server, &task, Duration::from_secs(86_460)).await;
    let problem = call_error(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Done",
                "open": [{
                    "kind": "note",
                    "text": "Overdue",
                    "passage": {"file": file["id"], "quote": "absent"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.failed");
    server.stop().await;
}

#[tokio::test]
async fn finish_task_resolves_quote_across_line_flush_boundary() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Flush boundary quote").await;
    let content = format!("{}needle{}", "x".repeat(4094), "y".repeat(4096));
    let file =
        upload_deliverable(&server, &agent, &task, ("requested", "wide.txt", &content)).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Found across flush",
                "open": [{
                    "kind": "note",
                    "text": "Boundary hit",
                    "passage": {"file": file["id"], "quote": "needle"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"]["lines"],
        json!({"start": 1, "end": 1})
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_caps_listed_passage_lines_and_counts_remainder() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Many matching lines").await;
    let content = "hit\n".repeat(12);
    let file =
        upload_deliverable(&server, &agent, &task, ("requested", "many.txt", &content)).await;
    let problem = call_error(
        &server,
        &agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Draft",
                "open": [{
                    "kind": "note",
                    "text": "Too many hits",
                    "passage": {"file": file["id"], "quote": "hit"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.passage_ambiguous");
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("is on 12 lines of")
            && detail.contains("lines 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, and 2 more"),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_keyed_repeat_after_file_change_returns_first_answer() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Keyed change replay").await;
    let file = upload_deliverable(
        &server,
        &agent,
        &task,
        ("requested", "faq.md", "<!--note-->\r\nUsers: 25\r\n"),
    )
    .await;
    let key = Uuid::now_v7().to_string();
    let args = json!({
        "task_id": task["task_id"],
        "idempotency_key": key,
        "result": {
            "headline": "Quote resolved",
            "open": [{
                "kind": "note",
                "text": "Check count",
                "passage": {"file": file["id"], "quote": "Users: 25"}
            }]
        }
    });
    let first = call(&server, &agent, "change_task", args.clone()).await;
    let detail = list_page(
        &server,
        &person,
        &format!("{}/files/F-1", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    erase_version(&server, detail["versions"][0]["id"].as_str().unwrap()).await;
    let repeat = call(&server, &agent, "change_task", args).await;
    // Replay returns the first write's result without re-running quote lookup against the changed file;
    // deleting v1 still redacts the erased file's passage on read.
    assert_eq!(repeat["outcome"], "done");
    assert_eq!(repeat["task_id"], first["task_id"]);
    assert_eq!(repeat["result_version"], first["result_version"]);
    assert_eq!(repeat["state_changed_at"], first["state_changed_at"]);
    assert_eq!(repeat["result"]["headline"], first["result"]["headline"]);
    assert_eq!(repeat["files"], json!([]));
    assert!(repeat["result"]["open"][0]["passage"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn finish_task_resolves_non_latin_quote_across_line_flush_boundary() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Non-Latin flush quote").await;
    let content = format!("{}日本語{}", "あ".repeat(1364), "え".repeat(1400));
    let file =
        upload_deliverable(&server, &agent, &task, ("requested", "wide.txt", &content)).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Found non-Latin quote",
                "open": [{
                    "kind": "note",
                    "text": "Boundary hit",
                    "passage": {"file": file["id"], "quote": "日本語"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"]["lines"],
        json!({"start": 1, "end": 1})
    );
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_resolves_passage_from_file_and_quote() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Checkpoint quote passage").await;
    let content = "<!--note-->\r\nUsers: 25\r\nTeams: 3\n";
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", content)).await;
    let added = call(
        &server,
        &agent,
        "add_checkpoint",
        json!({
            "task_id": task["task_id"],
            "headline": "Checked faq",
            "result": {
                "headline": "Quote resolved",
                "open": [{
                    "kind": "note",
                    "text": "Check the user count",
                    "passage": {"file": file["id"], "quote": "Users: 25"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        added["checkpoint"]["result"]["result"]["open"][0]["passage"],
        json!({
            "file": {"id": file["id"], "key": "F-1", "name": "T-1/faq.md", "short_link": file["short_link"]},
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        })
    );
    server.stop().await;
}

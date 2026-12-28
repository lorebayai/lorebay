use crate::helpers::done_body;
use std::fs;
use std::path::Path;
use std::process::Output;

use chrono::{DateTime, Utc};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;

use super::{
    PASSWORD, SECOND_USERNAME, Server, assert_success, assert_usage, body, content_input, create,
    create_entry, create_task, human_time, knowledge_json, knowledge_key, list_items, next_command,
    output_args, read_entry_version, request_key, run_list_hint, show_entry, space_path,
};

pub async fn contributor(server: &Server, space: &str) {
    server.seed_cli_sign_in(SECOND_USERNAME).await;
    assert_success(
        &server
            .run(&[
                "member",
                "add",
                SECOND_USERNAME,
                "--space",
                space,
                "--role",
                "contributor",
            ])
            .await,
    );
}

pub async fn person_request_json(server: &Server, arguments: &[&str]) -> Value {
    let mut command: Vec<String> = ["request"]
        .into_iter()
        .chain(arguments.iter().copied())
        .map(str::to_owned)
        .collect();
    if matches!(arguments[0], "approve" | "decline" | "revise") {
        let space = arguments
            .windows(2)
            .find(|pair| pair[0] == "--space")
            .map(|pair| pair[1])
            .unwrap();
        let proposal = request_proposal(server, space, arguments[1]).await;
        let id = proposal["id"].as_str().unwrap().to_owned();
        if arguments[0] == "revise" {
            if !command.iter().any(|arg| arg == "--proposal-id") {
                command.extend(["--proposal-id".to_owned(), id]);
            }
        } else {
            command[0] = "knowledge".to_owned();
            if arguments[0] == "decline"
                && let Some(index) = command.iter().position(|arg| arg == "--reason")
            {
                command[index] = "--text".into();
            }
            command[2] = arguments[1]
                .rsplit_once('#')
                .map_or(id.clone(), |(prefix, _)| format!("{prefix}#{id}"));
            if !command.iter().any(|arg| arg == "--hash") {
                command.extend([
                    "--hash".to_owned(),
                    proposal["hash"].as_str().unwrap().to_owned(),
                ]);
            }
        }
    }
    command.push("--json".to_owned());
    let output = server
        .run(&command.iter().map(String::as_str).collect::<Vec<_>>())
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    if arguments[0] == "list" {
        json!(list_items(&output))
    } else if arguments[0] == "show" {
        body(&output)
    } else {
        let result = done_body(&output);
        if matches!(arguments[0], "create" | "change" | "delete") {
            assert_eq!(result["requests"].as_array().unwrap().len(), 1);
        }
        parent_submission(result)
    }
}

pub async fn create_person_request(
    server: &Server,
    space: &str,
    name: &str,
    summary: &str,
    content: &str,
) -> Value {
    person_request_json(
        server,
        &[
            "create",
            name,
            "--space",
            space,
            "--summary",
            summary,
            "--content",
            content,
        ],
    )
    .await
}

pub async fn show_person_request(server: &Server, space: &str, key: &str) -> Value {
    let person_request = person_request_json(server, &["show", key, "--space", space]).await;
    let api = server
        .json(
            Method::GET,
            &format!("{}/requests/{key}", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    let mut record = person_request.clone();
    if let Some(mark) = record.as_object_mut().unwrap().remove("approval_version") {
        let mark = mark.as_str().unwrap();
        assert_eq!(mark.len(), 24);
        assert!(mark.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
    assert_eq!(api, record);
    let reference = format!("team/{space}#{key}");
    let output = server.run(&["request", "show", &reference, "--json"]).await;
    assert_success(&output);
    assert_eq!(body(&output), person_request);
    record
}

pub async fn submit_agent_person_request(
    server: &Server,
    space: &str,
    agent: &Value,
    task: &Value,
) -> Value {
    let task_id = task["task_id"].as_str().unwrap();
    let response = server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(space)),
            json!({
                "task_id":task_id, "proposals":[{"rationale":"Publish the agent guide", "action": "create", "path": "agent.md", "summary": "Agent guide\n\t\u{1b}[31m",
                "content": "# Shared\n\tcontent"}],
            }),
            agent["access_token"].as_str(),
        )
        .await["requests"][0].clone();
    parent_submission(response)
}

pub fn assert_person_request_fields(output: &Output, request: &Value, target: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    let mut fields = REQUEST_FIELDS
        .into_iter()
        .filter(|(_, field)| *field != "decisions" || request["proposals"][0].is_null())
        .map(|(label, field)| (label, field, request))
        .collect::<Vec<_>>();
    for assignment in request["assignments"].as_array().unwrap() {
        fields.push(("Assignment", "assignment", assignment));
    }
    for child in request["proposals"].as_array().unwrap() {
        assert!(
            format!(
                "{} {}",
                child["target"]["key"].as_str().unwrap(),
                child["target"]["path"].as_str().unwrap()
            )
            .contains(target)
        );
        for (label, field) in PROPOSAL_FIELDS {
            if field == "decisions" && expected_proposal_decisions(child).is_empty() {
                continue;
            }
            if field != "new_rule" || !child["new_rule"].is_null() {
                fields.push((label, field, child));
            }
        }
    }
    let expected = fields
        .into_iter()
        .map(|(label, field, value)| format!("{label}: {}\n", expected_field(value, field)))
        .collect::<String>();
    let actual = String::from_utf8_lossy(&output.stdout)
        .split_inclusive('\n')
        .scan(false, |diff, line| {
            *diff = line.starts_with("Change: ") || (*diff && line.starts_with("  "));
            Some(if *diff || line.starts_with("Approval version: ") {
                ""
            } else {
                line
            })
        })
        .collect::<String>();
    assert_eq!(actual, expected);
}

pub async fn assert_request_opened(server: &Server, space: &str, shown: &Value) {
    let base = format!("{}/team/{space}", server.url);
    let address = format!("{base}/requests/R-1");
    let request = server
        .run(&["request", "show", "R-1", "--space", space])
        .await;
    assert_success(&request);
    let entry = server
        .run(&["knowledge", "show", "K-1", "--space", space])
        .await;
    assert_success(&entry);
    let expected = [request.stdout, b"\n".to_vec(), entry.stdout].concat();
    let mut entry_address = Url::parse(&base).unwrap();
    entry_address.path_segments_mut().unwrap().extend([
        "knowledge",
        "guides",
        r#"a "quoted"\path ?#%+.md"#,
    ]);
    let mut focused = entry_address.clone();
    focused.set_query(Some("request=r-1"));
    let lowercase_key = format!("{base}/knowledge/k-1?request=r-1");
    for link in [address.as_str(), focused.as_str(), lowercase_key.as_str()] {
        let opened = server.run(&["open", link]).await;
        assert_success(&opened);
        assert!(opened.stderr.is_empty());
        assert_eq!(opened.stdout, expected);
    }
    let opened = server.run(&["open", &address, "--json"]).await;
    assert_success(&opened);
    assert!(opened.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&opened.stdout).lines().count(), 2);
    assert_eq!(
        list_items(&opened),
        vec![shown.clone(), show_entry(server, space, "K-1").await]
    );
    assert_older_entry_opened(server, space, entry_address).await;
    assert_eq!(show_person_request(server, space, "R-1").await, *shown);
}

pub async fn assert_person_request_pages(
    server: &Server,
    command: &[&str],
    expected: &[(u32, &str)],
) {
    for mode in ["human", "json"] {
        let mut output = server.run(&output_args(mode, command)).await;
        for (page, chunk) in expected.chunks(25).enumerate() {
            assert_success(&output);
            if mode == "json" {
                let rows = list_items(&output);
                assert_eq!(rows.len(), chunk.len());
                for (row, (number, _)) in rows.iter().zip(chunk) {
                    let person_request =
                        show_person_request(server, command[3], &request_key(number)).await;
                    assert_request_row(row, &person_request);
                }
            } else {
                let text = String::from_utf8_lossy(&output.stdout);
                assert_eq!(text.lines().count(), chunk.len() + 1);
                assert!(text.starts_with("Key\tStatus\tWaits on\tAsk\tProposals\n"));
                for (line, (number, target)) in text.lines().skip(1).zip(chunk) {
                    assert_eq!(line.split('\t').next(), Some(request_key(number).as_str()));
                    assert!(line.split('\t').nth(4).unwrap().contains(target));
                }
            }
            let hint = if mode == "json" {
                assert!(output.stderr.is_empty());
                next_command(&output)
            } else {
                String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .strip_prefix("Next page: ")
                    .map(str::to_owned)
            };
            assert_eq!(hint.is_none(), page + 1 == expected.len().div_ceil(25));
            if let Some(hint) = hint {
                assert!(hint.contains(" --after '"));
                assert!(hint.contains(" --space 'team/"));
                for pair in command[4..].as_chunks::<2>().0 {
                    assert!(hint.contains(&format!(
                        " {} '{}'",
                        pair[0],
                        pair[1].replace('\'', "'\\''")
                    )));
                }
                output = run_list_hint(server, &hint).await;
            }
        }
    }
}

pub async fn assert_person_request_error(
    server: &Server,
    output: &Output,
    request: (&str, &str, &str, Value),
    mode: &str,
) {
    let problem = person_request_problem(server, request).await;
    assert_eq!(
        output.status.code(),
        Some(problem["exit_code"].as_i64().unwrap() as i32)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stderr).unwrap(),
            problem
        );
    } else {
        let mut expected = problem["detail"].as_str().unwrap().to_owned();
        for error in problem["errors"].as_array().into_iter().flatten() {
            if error["detail"] != problem["detail"] {
                expected.push_str(&format!(": {}", error["detail"].as_str().unwrap()));
            }
        }
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("{expected}\n")
        );
    }
}

pub async fn assert_person_request_usage(server: &mut Server, space: &str) {
    server.stop();
    for mut command in [
        vec!["list", "--space", space, "--status", "decided"],
        vec![
            "change",
            &knowledge_key(1),
            "--version",
            "1",
            "--space",
            space,
        ],
        vec![
            "create",
            "missing.md",
            "--space",
            space,
            "--summary",
            "Summary",
        ],
        vec![
            "create",
            "both.md",
            "--space",
            space,
            "--summary",
            "Summary",
            "--content",
            "Text",
            "--content-file",
            "-",
        ],
        vec![
            "change",
            &knowledge_key(1),
            "--version",
            "1",
            "--space",
            space,
            "--content",
            "Text",
            "--content-file",
            "-",
        ],
    ] {
        command.insert(0, "request");
        command.extend(["--json"]);
        assert_usage(&server.run(&command).await);
    }
}

pub async fn assert_person_request_sources(server: &Server, space: &str, path: &Path) {
    let entry = create_entry(server, space, "guide.md", "Keep summary", "Original").await;
    let target = entry["key"].as_str().unwrap();
    fs::write(path, b"File change\r\n\tcontent\n").unwrap();
    let changed = person_request_json(
        server,
        &[
            "change",
            target,
            "--version",
            "1",
            "--space",
            space,
            "--content-file",
            path.to_str().unwrap(),
        ],
    )
    .await;
    assert_eq!(
        changed["proposals"][0]["new_content"],
        "File change\r\n\tcontent\n"
    );
    assert_eq!(changed["proposals"][0]["new_summary"], Value::Null);
    assert_request_stdin_sources(server, space).await;
    assert_person_request_file_limits(server, space, path, target).await;
    assert_invalid_person_request_files(server, space, path).await;
    assert_eq!(
        knowledge_json(server, &["show", target, "--space", space]).await["content"],
        "Original"
    );
}

pub async fn assert_empty_person_request_search(server: &Server, space: &str) {
    for mode in ["human", "json"] {
        let empty = server
            .run(&output_args(
                mode,
                &["request", "list", "--space", space, "--keyword", "absent"],
            ))
            .await;
        assert_success(&empty);
        assert!(empty.stderr.is_empty());
        if mode == "json" {
            assert!(list_items(&empty).is_empty());
        } else {
            assert_eq!(empty.stdout, b"Key\tStatus\tWaits on\tAsk\tProposals\n");
        }
    }
}

pub async fn propose_rollback(server: &Server, space: &str, target: &str) -> (Value, Value) {
    let prior = server
        .run_as(
            SECOND_USERNAME,
            &[
                "knowledge",
                "show",
                &knowledge_key(1),
                "--space",
                space,
                "--version",
                "1",
                "--json",
            ],
        )
        .await;
    assert_success(&prior);
    let prior = body(&prior).clone();
    let output = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "change",
                target,
                "--version",
                "3",
                "--space",
                space,
                "--summary",
                prior["summary"].as_str().unwrap(),
                "--content",
                prior["content"].as_str().unwrap(),
                "--json",
            ],
        )
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    let person_request = parent_submission(body(&output).clone());
    assert_eq!(
        person_request["proposals"][0]["decisions"],
        json!([{ "operation":"decline_knowledge", "label":"Decline", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }])
    );
    let mut person_request = person_request;
    person_request["proposals"][0]["decisions"] = json!([{ "operation":"approve_knowledge", "label":"Approve", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" },{ "operation":"decline_knowledge", "label":"Decline", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }]);
    person_request["decisions"] = person_request["proposals"][0]["decisions"].clone();
    assert_eq!(
        show_person_request(server, space, &request_key(1)).await,
        person_request
    );
    (prior, person_request)
}

pub async fn assert_human_request_creation(server: &Server, space: &str, content: &str) {
    let created = server
        .run(&[
            "request",
            "create",
            "human.md",
            "--space",
            space,
            "--summary",
            "Human",
            "--content",
            content,
        ])
        .await;
    assert_person_request_fields(
        &created,
        &show_person_request(server, space, &request_key(2)).await,
        "human.md",
    );
    let notice = server
        .run(&[
            "request",
            "create",
            "notice.md",
            "--space",
            space,
            "--summary",
            "Notice",
            "--content",
            "password=secret12",
        ])
        .await;
    assert_success(&notice);
    assert_eq!(
        String::from_utf8_lossy(&notice.stderr),
        "1 secret removed from R-3's proposal; rotate it.\n"
    );
    assert!(
        String::from_utf8_lossy(&notice.stdout).contains("password=[secret removed by Lorebay]")
    );
}

pub async fn assert_pending_request_listing(server: &Server, space: &str) {
    let list = server
        .run(&["request", "list", "--space", space, "--status", "pending"])
        .await;
    assert_success(&list);
    let text = String::from_utf8(list.stdout).unwrap();
    assert!(text.starts_with("Key\tStatus\tWaits on\tAsk\tProposals\n"));
    assert!(text.contains(r#"K-1 guide "quoted"\path.md"#));
    assert!(text.contains("R-7\tpending\t"));
    assert!(text.contains("draft \"quoted\"\\new.md revision 1 pending create Draft"));
    assert!(text.contains("New \\t\\u{1b}[31m"));
}

pub async fn assert_keyword_request_pages(server: &Server, space: &str, keyword: &str) {
    assert_person_request_pages(
        server,
        &["request", "list", "--space", space, "--keyword", keyword],
        &[
            (6, r"K-5 needle 'quoted' %_\ &?"),
            (5, r"K-5 needle 'quoted' %_\ &?"),
            (3, r"draft/needle 'quoted' %_\ &?"),
            (2, "two.md"),
            (1, "K-1 one.md"),
        ],
    )
    .await;
    assert_person_request_pages(
        server,
        &[
            "request",
            "list",
            "--space",
            space,
            "--status",
            "pending",
            "--keyword",
            keyword,
        ],
        &[
            (6, r"K-5 needle 'quoted' %_\ &?"),
            (5, r"K-5 needle 'quoted' %_\ &?"),
            (3, r"draft/needle 'quoted' %_\ &?"),
        ],
    )
    .await;
    assert_many_keyword_requests(server, space, keyword).await;
}

pub async fn assert_current_request_approval(server: &Server, space: &str, person_request: &Value) {
    let key = request_key(1);
    let proposal = request_proposal_id(server, space, &key).await;
    let entry_key = knowledge_key(1);
    person_request_json(
        server,
        &[
            "revise",
            &key,
            "--space",
            space,
            "--content",
            person_request["proposals"][0]["new_content"]
                .as_str()
                .unwrap(),
        ],
    )
    .await;
    let approved = server
        .run(&[
            "knowledge",
            "approve",
            &proposal,
            "--space",
            space,
            "--hash",
            show_person_request(server, space, &key).await["proposals"][0]["hash"]
                .as_str()
                .unwrap(),
        ])
        .await;
    let decided = show_person_request(server, space, &key).await;
    assert_person_request_fields(&approved, &decided, "K-1 renamed.md");
    assert_eq!(decided["proposals"][0]["status"], "approved");
    assert_eq!(decided["decided_by"], server.username);
    assert!(decided["decided_at"].as_str().unwrap().ends_with('Z'));
    assert!(decided.get("outdated").is_none());
    let entry = show_entry(server, space, &entry_key).await;
    assert_eq!(entry["path"], "renamed.md");
    assert_eq!(entry["summary"], "Intervening");
    assert_eq!(
        entry["content"],
        person_request["proposals"][0]["new_content"]
    );
    assert_eq!(entry["version"], 3);
}

pub async fn assert_no_knowledge(server: &Server, space: &str) {
    assert_eq!(
        knowledge_json(server, &["list", "--space", space]).await,
        json!([])
    );
}

pub async fn assert_many_keyword_requests(server: &Server, space: &str, keyword: &str) {
    for number in 0..26 {
        create_person_request(
            server,
            space,
            &format!("page-{number:02}.md"),
            keyword,
            "Content",
        )
        .await;
    }
    let page_names: Vec<_> = (0..26)
        .rev()
        .map(|number| format!("page-{number:02}.md"))
        .collect();
    let expected: Vec<_> = page_names
        .iter()
        .enumerate()
        .map(|(index, name)| ((32 - index) as u32, name.as_str()))
        .chain([
            (6, r"K-5 needle 'quoted' %_\ &?"),
            (5, r"K-5 needle 'quoted' %_\ &?"),
            (3, r"draft/needle 'quoted' %_\ &?"),
            (2, "two.md"),
            (1, "K-1 one.md"),
        ])
        .collect();
    assert_person_request_pages(
        server,
        &["request", "list", "--space", space, "--keyword", keyword],
        &expected,
    )
    .await;
    assert_empty_person_request_search(server, space).await;
}

pub async fn create_contributor_request(server: &Server, space: &str) {
    let created = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "create",
                "guide.md",
                "--space",
                space,
                "--summary",
                "Summary",
                "--content",
                "Content",
                "--json",
            ],
        )
        .await;
    assert_success(&created);
}

pub fn parent_submission(mut value: Value) -> Value {
    if let Some(request) = value
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|requests| requests.first())
    {
        value = request.clone();
    }
    value.as_object_mut().unwrap().remove("say");
    value.as_object_mut().unwrap().remove("address");
    if let Some(ids) = value
        .as_object_mut()
        .and_then(|object| object.remove("proposal_ids"))
    {
        assert_eq!(ids.as_array().unwrap().len(), 1);
        assert!(
            value["proposals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|proposal| proposal["id"] == ids[0])
        );
    }
    value
}

pub async fn request_proposal_id(server: &Server, space: &str, key: &str) -> String {
    request_proposal(server, space, key).await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn request_proposal(server: &Server, space: &str, key: &str) -> Value {
    let key = key.rsplit_once('#').map_or(key, |(_, key)| key);
    let parent = server
        .json(
            Method::GET,
            &format!("{}/requests/{key}", space_path(space)),
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    assert_eq!(parent["proposals"].as_array().unwrap().len(), 1);
    parent["proposals"][0].clone()
}

const REQUEST_FIELDS: [(&str, &str); 9] = [
    ("Key", "key"),
    ("Status", "status"),
    ("Waits on", "waits_on"),
    ("Requested by", "requested_by"),
    ("Source task", "from_task_key"),
    ("Created at", "created_at"),
    ("Decided by", "decided_by"),
    ("Decided at", "decided_at"),
    ("Decisions", "decisions"),
];

const PROPOSAL_FIELDS: [(&str, &str); 25] = [
    ("Proposal", "id"),
    ("Action", "action"),
    ("Status", "status"),
    ("Target", "target"),
    ("Rule change", "rule_change"),
    ("Proposed rule", "new_rule"),
    ("Proposed path", "new_path"),
    ("Proposed name", "new_name"),
    ("Clear name", "clear_name"),
    ("Proposed summary", "new_summary"),
    ("Content", "new_content"),
    ("Base version", "base_version"),
    ("Base path", "base_path"),
    ("Base name", "base_name"),
    ("Revision", "revision"),
    ("Hash", "hash"),
    ("Outdated", "outdated"),
    ("Submitting agent", "requester_agent_name"),
    ("Rationale", "rationale"),
    ("Revised by", "revised_by"),
    ("Revised at", "revised_at"),
    ("Decided by", "decided_by"),
    ("Decided at", "decided_at"),
    ("Decline reason", "reject_reason"),
    ("Decisions", "decisions"),
];

const LATER_VERSION: &str = "A later version exists: version 2.";

fn expected_field(record: &Value, field: &str) -> String {
    let value = match (field, &record[field]) {
        ("status", Value::String(value))
            if value == "stale"
                && (record.get("action").is_some() || record["kind"] == "proposal") =>
        {
            "Entry was removed".into()
        }
        ("outdated", Value::Bool(true)) => format!(
            "Needs redoing · the entry changed since (written for version {})",
            record["base_version"]
        ),
        ("revised_by", _) if record["reviser_agent_name"].is_string() => {
            record["reviser_agent_name"].as_str().unwrap().to_owned()
        }
        ("assignment", _) => format!(
            "{} -> {}: {} at {}",
            record["from"]["name"].as_str().unwrap_or("Unassigned"),
            record["to"]["name"].as_str().unwrap_or("Unassigned"),
            record["cause"].as_str().unwrap(),
            human_time(&record["at"])
        ),
        ("rationale", Value::String(value)) => format!(
            "\"{value}\" — {}",
            record["requester_agent_name"].as_str().unwrap()
        ),
        ("target", _) => format!(
            "{} {}",
            record["target"]["key"].as_str().unwrap(),
            record["target"]["path"].as_str().unwrap()
        ),
        ("decisions", Value::Array(_)) if record.get("proposed_title").is_some() => format!(
            "{}: {}",
            record["proposed_title"].as_str().unwrap(),
            expected_proposal_decisions(record)
        ),
        ("decisions", Value::Array(decisions)) => expected_decisions(decisions),
        ("new_content", Value::String(value)) => value.replace('\n', "\n  "),
        ("waits_on", Value::Null) => "Unassigned".into(),
        ("waits_on", person) => person["name"].as_str().unwrap().to_owned(),
        (_, Value::Null) => String::new(),
        (_, value) if field.ends_with("_at") => human_time(value),
        (_, Value::String(value)) => value.clone(),
        (_, value) => value.to_string(),
    };
    value
        .chars()
        .flat_map(|character| {
            if (character.is_control() || character == '\u{202e}')
                && !(field == "new_content" && matches!(character, '\n' | '\t'))
            {
                character.escape_default().collect::<Vec<_>>()
            } else {
                vec![character]
            }
        })
        .collect()
}

fn expected_proposal_decisions(record: &Value) -> String {
    record["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|decision| {
            record["outdated"] != true || decision["operation"] != "approve_knowledge"
        })
        .map(expected_decision)
        .collect::<Vec<_>>()
        .join(", ")
}

fn expected_decisions(decisions: &[Value]) -> String {
    decisions
        .iter()
        .map(expected_decision)
        .collect::<Vec<_>>()
        .join(", ")
}

fn expected_decision(decision: &Value) -> String {
    let label = decision["label"]
        .as_str()
        .unwrap_or("<missing decision label>");
    if decision["requires_step_up"].as_bool() == Some(true) {
        let limit = decision["channel_limit"].as_str().unwrap_or("step_up_page");
        format!("{label} (requires step-up · {limit})")
    } else {
        label.to_owned()
    }
}

async fn assert_older_entry_opened(server: &Server, space: &str, mut address: Url) {
    address.set_query(Some("r=1"));
    let older = server.run(&["open", address.as_str()]).await;
    assert_success(&older);
    let first = server
        .run(&[
            "knowledge",
            "show",
            "K-1",
            "--space",
            space,
            "--version",
            "1",
        ])
        .await;
    assert_success(&first);
    assert_eq!(
        String::from_utf8(older.stdout).unwrap(),
        format!(
            "{}{LATER_VERSION}\n",
            String::from_utf8(first.stdout).unwrap()
        )
    );
    let mut first_json = read_entry_version(server, space, "K-1", 1).await;
    first_json["latest_version"] = json!(2);
    first_json["notice"] = json!(LATER_VERSION);
    let older_json = server.run(&["open", address.as_str(), "--json"]).await;
    assert_success(&older_json);
    assert_eq!(body(&older_json), first_json);
}

async fn assert_request_stdin_sources(server: &Server, space: &str) {
    for arguments in [
        vec![
            "request",
            "create",
            "stdin.md",
            "--space",
            space,
            "--summary",
            "Input",
            "--content-file",
            "-",
            "--json",
        ],
        vec![
            "request",
            "change",
            "guide.md",
            "--version",
            "1",
            "--space",
            space,
            "--content-file",
            "-",
            "--json",
        ],
    ] {
        let output = content_input(server, &arguments, b"stdin\r\n\tcontent\n").await;
        assert_success(&output);
        assert!(output.stderr.is_empty());
        let person_request = parent_submission(body(&output).clone());
        assert_eq!(
            person_request["proposals"][0]["new_content"],
            "stdin\r\n\tcontent\n"
        );
        assert_request_readback(server, space, &person_request).await;
        assert_usage(&content_input(server, &arguments, &[0xff]).await);
    }
}

async fn assert_person_request_file_limits(
    server: &Server,
    space: &str,
    path: &Path,
    target: &str,
) {
    for bytes in [vec![b'x'; 50_000], vec![b'x'; 50_000 + 1], Vec::new()] {
        fs::write(path, &bytes).unwrap();
        for mut arguments in [
            vec!["create", "limit.md", "--space", space, "--summary", "Limit"],
            vec!["change", target, "--version", "1", "--space", space],
        ] {
            arguments.insert(0, "request");
            arguments.extend(["--content-file", path.to_str().unwrap(), "--json"]);
            let output = server.run(&arguments).await;
            if bytes.len() == 50_000 {
                assert_success(&output);
                let person_request = parent_submission(body(&output).clone());
                assert_eq!(
                    person_request["proposals"][0]["new_content"]
                        .as_str()
                        .unwrap()
                        .as_bytes(),
                    bytes
                );
                assert_eq!(
                    show_person_request(server, space, person_request["key"].as_str().unwrap())
                        .await,
                    person_request
                );
            } else {
                assert_eq!(output.status.code(), Some(2));
                assert!(output.stdout.is_empty());
                let error: Value = serde_json::from_slice(&output.stderr).unwrap();
                assert_eq!(error["code"], "validation.failed");
            }
        }
    }
}

async fn person_request_problem(server: &Server, request: (&str, &str, &str, Value)) -> Value {
    let (space, key, action, input) = request;
    let credentials = request_caller_credentials(server, action);
    let response = server
        .client
        .post(format!(
            "{}/api{}/knowledge/proposals/{key}/{action}",
            server.url,
            space_path(space)
        ))
        .bearer_auth(credentials["access_token"].as_str().unwrap())
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        if action == "approve" {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        }
    );
    let problem: Value = response.json().await.unwrap();
    assert_eq!(
        problem["code"],
        if action == "approve" {
            "access.role_not_allowed"
        } else {
            "validation.failed"
        }
    );
    problem
}

async fn assert_invalid_person_request_files(server: &Server, space: &str, path: &Path) {
    fs::write(path, [0xff, 0xfe]).unwrap();
    for source in [
        path.to_path_buf(),
        server.directory.path().join("missing.md"),
        server.directory.path().to_path_buf(),
    ] {
        for mut arguments in [
            vec![
                "create",
                "invalid.md",
                "--space",
                space,
                "--summary",
                "Summary",
            ],
            vec![
                "change",
                &knowledge_key(1),
                "--version",
                "1",
                "--space",
                space,
            ],
        ] {
            arguments.insert(0, "request");
            arguments.extend(["--content-file", source.to_str().unwrap(), "--json"]);
            assert_usage(&server.run(&arguments).await);
        }
    }
}

fn assert_request_row(row: &Value, request: &Value) {
    let mut expected = request.clone();
    let object = expected.as_object_mut().unwrap();
    for field in ["from_task_key", "decided_by", "decided_at"] {
        object.remove(field);
    }
    for child in expected["proposals"].as_array_mut().unwrap() {
        child.as_object_mut().unwrap().remove("new_content");
    }
    assert_eq!(row, &expected);
}

fn request_caller_credentials(server: &Server, action: &str) -> Value {
    if action == "approve" {
        server.credentials_at(&server.directory.path().join(SECOND_USERNAME))
    } else {
        server.credentials()
    }
}

async fn assert_request_readback(server: &Server, space: &str, request: &Value) {
    assert_eq!(
        show_person_request(server, space, request["key"].as_str().unwrap()).await,
        *request
    );
}

pub async fn ask_approval_request(
    server: &Server,
    space: &str,
    agent: &Value,
    task: Option<&Value>,
) -> Value {
    ask_request(
        server,
        space,
        agent,
        (
            "ask-approval",
            json!({
                "action":"Publish the release", "task_id":task.map(|task| &task["task_id"]),
            }),
        ),
    )
    .await
}

pub async fn ask_question_request(server: &Server, space: &str, agent: &Value) -> Value {
    ask_request(
        server,
        space,
        agent,
        ("ask", json!({"question":"Which release?"})),
    )
    .await
}

pub async fn ask_request(
    server: &Server,
    space: &str,
    agent: &Value,
    (path, mut input): (&str, Value),
) -> Value {
    let people = server
        .json(
            Method::GET,
            "/api/v1/namespaces/team/people",
            Value::Null,
            server.credentials()["access_token"].as_str(),
        )
        .await;
    input["to"] = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == server.username)
        .unwrap()["id"]
        .clone();
    server
        .json(
            Method::POST,
            &format!("{}/requests/{path}", space_path(space)),
            input,
            agent["access_token"].as_str(),
        )
        .await
}

pub fn assert_decision_receipt(output: &Output, request: &Value, verb: &str, reason: &str) {
    assert_success(output);
    assert!(output.stderr.is_empty());
    let resolution = &request["resolution"];
    let (name, time, channel) = if resolution.is_object() {
        (
            resolution["by"]["name"].as_str().unwrap(),
            resolution["resolved_at"].as_str().unwrap(),
            format!(" · {}", resolution["channel"].as_str().unwrap()),
        )
    } else {
        (
            request["decided_by"].as_str().unwrap(),
            request["decided_at"].as_str().unwrap(),
            String::new(),
        )
    };
    let key = request["key"].as_str().unwrap();
    let clock = DateTime::parse_from_rfc3339(time)
        .unwrap()
        .with_timezone(&Utc)
        .format("%-I:%M %p");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{key} {verb} by {name}{channel} · {clock}{reason}\n")
    );
}

pub async fn assert_request_decision_failure(
    server: &Server,
    space: &str,
    key: &str,
    action: &str,
    code: &str,
) -> Value {
    let arguments = ["request", action, key, "--space", space];
    assert_request_command_failure(server, &arguments, code).await
}

pub async fn assert_request_command_failure(
    server: &Server,
    arguments: &[&str],
    code: &str,
) -> Value {
    let output = server.run(&output_args("json", arguments)).await;
    let exit = if code == "validation.failed" { 2 } else { 1 };
    assert_eq!(output.status.code(), Some(exit));
    assert!(output.stdout.is_empty());
    let problem: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(problem["code"], code);
    let human = server.run(arguments).await;
    assert_eq!(human.status.code(), Some(exit));
    assert!(human.stdout.is_empty());
    let mut sentence = problem["detail"].as_str().unwrap().to_owned();
    for error in problem["errors"].as_array().into_iter().flatten() {
        if error["detail"] != problem["detail"] {
            sentence.push_str(&format!(": {}", error["detail"].as_str().unwrap()));
        }
    }
    assert_eq!(
        String::from_utf8_lossy(&human.stderr),
        format!("{sentence}\n")
    );
    problem
}

pub async fn assert_own_request_approval_refused(server: &Server, space: &str) {
    let own = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "create",
                "own.md",
                "--space",
                space,
                "--summary",
                "Own",
                "--content",
                "Own",
                "--json",
            ],
        )
        .await;
    assert_success(&own);
    let own = body(&own)["requests"][0].clone();
    let refused = server
        .run_as(
            SECOND_USERNAME,
            &[
                "request",
                "approve",
                own["key"].as_str().unwrap(),
                "--space",
                space,
                "--json",
            ],
        )
        .await;
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&refused.stderr).unwrap()["code"],
        "access.role_not_allowed"
    );
    assert_eq!(
        show_person_request(server, space, own["key"].as_str().unwrap()).await["status"],
        "pending"
    );
}

pub async fn assert_json_request_decline(server: &Server, space: &str) {
    let request = create_person_request(server, space, "json.md", "Draft", "Draft").await;
    let key = request["key"].as_str().unwrap();
    let output = server
        .run(&[
            "request",
            "decline",
            key,
            "--space",
            space,
            "--reason",
            "not_needed",
            "--text",
            "Not now",
            "--json",
        ])
        .await;
    assert_success(&output);
    let shown = show_person_request(server, space, key).await;
    assert_eq!(done_body(&output), shown);
    assert_eq!(
        shown["proposals"][0]["reject_reason"],
        "Not needed: Not now"
    );
}

pub async fn server_without_step_up() -> Server {
    Server::signed_in_with(json!({"release": {"step_up": false}})).await
}

/// A default server, and an agent's Rule changes in one request.
pub async fn rule_request(names: &[&str]) -> (Server, String, Value) {
    rule_request_on(Server::signed_in().await, names).await
}

pub async fn rule_request_on(server: Server, names: &[&str]) -> (Server, String, Value) {
    let space = create(&server, "Team").await;
    let agent = server.agent("Juno").await;
    let task = create_task(&server, &space, &agent, "Set rules").await;
    let mut proposals = Vec::new();
    for name in names {
        let entry = create_entry(&server, &space, name, "Rule", "Body").await;
        proposals.push(
            json!({"action":"change", "target_key":entry["key"], "version":1,
            "rule":true, "rationale":"Make it binding"}),
        );
    }
    let submitted = server
        .json(
            Method::POST,
            &format!("{}/knowledge/propose", space_path(&space)),
            json!({"task_id":task["task_id"], "proposals":proposals}),
            agent["access_token"].as_str(),
        )
        .await;
    let key = submitted["requests"][0]["key"].as_str().unwrap();
    let request = show_person_request(&server, &space, key).await;
    (server, space, request)
}

/// Gives the step-up for one change and approves it, as the step-up page does.
pub async fn approve_on_step_up_page(
    server: &Server,
    space: &str,
    request: &Value,
    change: &Value,
) {
    let session = server.web_session(&server.username).await;
    server
        .internal_json(
            Method::POST,
            "/v1/namespaces/team/step-ups",
            json!({"request":request["id"], "decision":"approve", "proposal":change["id"],
                "hash":change["hash"], "password":PASSWORD}),
            Some(&session),
        )
        .await;
    let id = change["id"].as_str().unwrap();
    server
        .internal_json(
            Method::POST,
            &format!("/v1/namespaces/team/spaces/{space}/knowledge/proposals/{id}/approve"),
            json!({"hash":change["hash"]}),
            Some(&session),
        )
        .await;
}

/// `request approve` and `knowledge approve`, both for the request's first change.
pub fn rule_approvals<'a>(space: &'a str, request: &'a Value) -> [Vec<&'a str>; 2] {
    let change = &request["proposals"][0];
    let [key, id, hash] =
        [&request["key"], &change["id"], &change["hash"]].map(|value| value.as_str().unwrap());
    [
        vec!["request", "approve", key, "--space", space],
        vec!["knowledge", "approve", id, "--hash", hash, "--space", space],
    ]
}

pub fn step_up_line(request: &Value) -> String {
    format!(
        "{} changes a Rule, so it steps up. Approve it on the step-up page: {}\n",
        request["key"].as_str().unwrap(),
        request["short_link"].as_str().unwrap()
    )
}

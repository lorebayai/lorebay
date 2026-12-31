use crate::helpers::done_body;
use std::process::Output;

use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    PASSWORD, SECOND_USERNAME, Server, assert_success, body, create, create_entry, create_task,
    human_time, knowledge_json, knowledge_key, list_items, output_args, request_key, space_path,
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
        .filter(|(_, field)| match *field {
            "decisions" => request["proposals"][0].is_null(),
            "waits_on" => request["status"] == "pending",
            _ => true,
        })
        .filter_map(|(label, field)| {
            expected_label(request, label, field).map(|label| (label, field, request))
        })
        .collect::<Vec<_>>();
    let history = request["hand_offs"]
        .as_array()
        .filter(|list| !list.is_empty())
        .or_else(|| request["assignments"].as_array())
        .unwrap();
    for entry in history {
        fields.push(("Assignment", "assignment", entry));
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
            if (field != "new_rule" || !child["new_rule"].is_null())
                && (field != "channel" || child["channel"].is_string())
                && let Some(label) = expected_label(child, label, field)
            {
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
    assert_eq!(person_request["proposals"][0]["viewed"], false);
    person_request["interval"] = json!(1);
    person_request["proposals"][0]["decisions"] = json!([{ "operation":"approve_knowledge", "label":"Approve", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" },{ "operation":"decline_knowledge", "label":"Decline", "required_parts":[], "bound":{"proposal":person_request["proposals"][0]["id"],"hash":person_request["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }]);
    person_request["decisions"] = person_request["proposals"][0]["decisions"].clone();
    person_request["proposals"][0]["viewed"] = json!(true);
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

pub async fn assert_no_knowledge(server: &Server, space: &str) {
    assert_eq!(
        knowledge_json(server, &["list", "--space", space]).await,
        json!([])
    );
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

const PROPOSAL_FIELDS: [(&str, &str); 26] = [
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
    ("Channel", "channel"),
    ("Decline reason", "reject_reason"),
    ("Decisions", "decisions"),
];

fn expected_label(record: &Value, label: &'static str, field: &str) -> Option<&'static str> {
    match (record["status"].as_str(), field) {
        (Some("withdrawn"), "decided_by") => record[field].as_str().map(|_| "Withdrawn by"),
        (Some("withdrawn"), "decided_at") => Some("Withdrawn at"),
        (Some("stale"), "decided_by") => None,
        (Some("stale"), "decided_at") => Some("Closed at"),
        _ => Some(label),
    }
}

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
        ("assignment", _) => expected_assignment(record),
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

fn expected_assignment(record: &Value) -> String {
    let format_person = |person: &Value| {
        if person.is_null() {
            "Unassigned".to_owned()
        } else {
            let name = person["name"].as_str().unwrap();
            if person["former"] == true {
                format!("{name} · former member")
            } else {
                name.to_owned()
            }
        }
    };
    let reason = record["reason"]
        .as_str()
        .or_else(|| record["cause"].as_str())
        .unwrap();
    format!(
        "{} -> {}: {reason} at {}",
        format_person(&record["from"]),
        format_person(&record["to"]),
        human_time(&record["at"])
    )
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
        .format("%-I:%M %p UTC");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{key} {verb} by {name}{channel} · {clock}{reason}\n")
    );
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

pub fn step_up_line(request: &Value) -> String {
    format!(
        "{} changes a Rule, so it steps up. Approve it on the step-up page: {}\n",
        request["key"].as_str().unwrap(),
        request["short_link"].as_str().unwrap()
    )
}

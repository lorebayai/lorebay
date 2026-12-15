use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::{Space, is_knowledge_key, resolve_sign_in};
use crate::args::{ContentOptions, KnowledgeChanges, Page, PersonRequestCommand};
use crate::constants::{CODE, REQUEST_GROUP};
use crate::credentials::{Session, Store};
use crate::error::Result;
use crate::http::Http;
use crate::output::{self, Field, Fields, Outcome};

use super::{Listing, api_path, content, display_field, display_value, list_page};

pub(super) async fn run(command: PersonRequestCommand, store: &Store) -> Result<Outcome> {
    match command {
        PersonRequestCommand::Approve {
            space,
            person_request,
            revision,
        } => approve(store, (space, person_request), revision).await,
        PersonRequestCommand::Change {
            space,
            entry,
            changes,
            version,
        } => change(store, (space, entry), version, changes).await,
        PersonRequestCommand::Create {
            space,
            path,
            name,
            summary,
            content: source,
        } => create(store, &space, (path, name), summary, source).await,
        PersonRequestCommand::Delete {
            space,
            entry,
            version,
        } => delete(store, (space, entry), version).await,
        PersonRequestCommand::List {
            space,
            status,
            keyword,
            page,
        } => {
            let filters = [
                ("status", status.map(|status| status.as_str().to_owned())),
                ("keyword", keyword),
            ];
            list(store, &space, page, filters).await
        }
        PersonRequestCommand::Reject {
            space,
            person_request,
            reason,
            revision,
        } => reject(store, (space, person_request), reason, revision).await,
        PersonRequestCommand::Revise {
            space,
            person_request,
            proposal_id,
            changes,
        } => revise(store, (space, person_request), &proposal_id, changes).await,
        PersonRequestCommand::Show {
            space,
            person_request,
        } => show_request(store, space.as_deref(), &person_request).await,
        PersonRequestCommand::Withdraw {
            space,
            person_request,
        } => withdraw(store, space.as_deref(), &person_request).await,
    }
}

pub(super) async fn show(space: &Space, person_request: &str) -> Result<Outcome> {
    request(
        &space.session,
        (Method::GET, space.path(&[PERSON_REQUESTS, person_request])?),
        None,
        None,
    )
    .await
}

const PERSON_REQUESTS: &str = "requests";

async fn show_request(
    store: &Store,
    supplied: Option<&str>,
    person_request: &str,
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied, person_request, REQUEST_GROUP)?;
    show(&space, &key).await
}

async fn withdraw(store: &Store, space: Option<&str>, person_request: &str) -> Result<Outcome> {
    let (session, path) = if space.is_none() && Uuid::parse_str(person_request).is_ok() {
        let session = resolve_sign_in(store, REQUEST_GROUP)?;
        let path = api_path(&[
            "namespaces",
            &session.sign_in.namespace,
            "requests",
            person_request,
            "withdraw",
        ])?;
        (session, path)
    } else {
        let (space, key) = Space::item(store, space, person_request, REQUEST_GROUP)?;
        let path = space.path(&[PERSON_REQUESTS, &key, "withdraw"])?;
        (space.session, path)
    };
    request(&session, (Method::POST, path), Some(&json!({})), None).await
}

async fn change(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    version: i64,
    changes: KnowledgeChanges,
) -> Result<Outcome> {
    let (space, key) = Space::knowledge(store, supplied.as_deref(), &entry, REQUEST_GROUP)?;
    let mut body = target("change", &key, version);
    let (text, digest) = content::read(changes.content)?;
    for (field, value) in [
        ("path", changes.path),
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    submit(&space, &body, digest.as_deref()).await
}

async fn delete(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    version: i64,
) -> Result<Outcome> {
    let (space, key) = Space::knowledge(store, supplied.as_deref(), &entry, REQUEST_GROUP)?;
    submit(&space, &target("delete", &key, version), None).await
}

async fn revise(
    store: &Store,
    (supplied, person_request): (Option<String>, String),
    proposal_id: &str,
    changes: KnowledgeChanges,
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &person_request, REQUEST_GROUP)?;
    let (text, digest) = content::read(changes.content)?;
    let mut body = json!({"proposal_id": proposal_id});
    for (field, value) in [
        ("path", changes.path),
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    request(
        &space.session,
        (
            Method::POST,
            space.path(&[PERSON_REQUESTS, &key, "revisions"])?,
        ),
        Some(&body),
        digest.as_deref(),
    )
    .await
}

async fn create(
    store: &Store,
    supplied: &str,
    (path, name): (String, Option<String>),
    summary: String,
    source: ContentOptions,
) -> Result<Outcome> {
    let space = Space::resolve(store, supplied, REQUEST_GROUP)?;
    let (text, digest) = content::read(source)?;
    let body = json!({
        "action": "create", "path":path, "name": name, "summary": summary,
        "content": text,
    });
    submit(&space, &body, digest.as_deref()).await
}

async fn decide(
    space: &Space,
    person_request: &str,
    action: &str,
    body: Option<&Value>,
) -> Result<Outcome> {
    request(
        &space.session,
        (
            Method::POST,
            space.path(&["knowledge", "proposals", person_request, action])?,
        ),
        body,
        None,
    )
    .await
}

async fn list(
    store: &Store,
    supplied: &str,
    page: Page,
    filters: [(&'static str, Option<String>); 2],
) -> Result<Outcome> {
    let space = Space::resolve(store, supplied, REQUEST_GROUP)?;
    let query: Vec<_> = filters
        .into_iter()
        .filter_map(|(field, value)| value.map(|value| (field, value)))
        .collect();
    let mut command = format!("request list --space {}", space.argument());
    for (name, value) in &query {
        command.push_str(&format!(" --{name} {}", output::shell_word(value)));
    }
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[PERSON_REQUESTS])?)
            .command(command)
            .query(query)
            .columns(vec!["Key", "Status", "Waits on", "Proposals"])
            .fields(vec!["key", "status", "waits_on", "proposals"])
            .display_field(person_request_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn person_request_field(request: &Value, field: &str) -> String {
    if field == "status"
        && request["status"] == "withdrawn"
        && request["cause"] == "task_ended"
        && let Some(key) = request["task"]["key"].as_str()
    {
        return format!("withdrawn: {key} ended");
    }
    match field {
        "waits_on" if request["waits_on"].is_null() => "Unassigned".to_owned(),
        "waits_on" => display_value(&request["waits_on"]["name"]),
        "target" => format!(
            "{} {}",
            display_value(&request["target"]["key"]),
            display_value(&request["target"]["path"])
        ),
        "proposals" => request["proposals"]
            .as_array()
            .map(|proposals| {
                proposals
                    .iter()
                    .map(|proposal| {
                        format!(
                            "{} {} {} revision {} {} {} outdated {} {}",
                            display_value(&proposal["id"]),
                            display_value(&proposal["target"]["key"]),
                            display_value(&proposal["target"]["path"]),
                            display_value(&proposal["revision"]),
                            display_value(&proposal["status"]),
                            display_value(&proposal["action"]),
                            display_value(&proposal["outdated"]),
                            display_value(&proposal["new_summary"])
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default(),
        "rationale" => proposal_rationale(request),
        "decisions" => request["decisions"]
            .as_array()
            .map(|decisions| {
                decisions
                    .iter()
                    .map(|decision| {
                        decision["label"]
                            .as_str()
                            .or_else(|| decision["operation"].as_str())
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        field => display_field(request, field),
    }
}

fn proposal_rationale(proposal: &Value) -> String {
    proposal["rationale"]
        .as_str()
        .map(|rationale| {
            format!(
                "\"{rationale}\" — {}",
                display_value(&proposal["requester_agent_name"])
            )
        })
        .unwrap_or_default()
}

async fn request(
    session: &Session,
    (method, path): (Method, String),
    body: Option<&Value>,
    digest: Option<&str>,
) -> Result<Outcome> {
    let response = Http::new()?
        .authorized_input(session, (method, &path), body, digest)
        .await?;
    let body = response
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|requests| requests.first())
        .unwrap_or(&response);
    let request = body;
    let mut values = [
        ("Key", "key"),
        ("Status", "status"),
        ("Waits on", "waits_on"),
        ("Requested by", "requested_by"),
        ("Source task", "from_task_key"),
        ("Created at", "created_at"),
        ("Decided by", "decided_by"),
        ("Decided at", "decided_at"),
        ("Decisions", "decisions"),
    ]
    .into_iter()
    .map(|(label, field)| {
        let value = person_request_field(request, field);
        Field::SingleLine(label, value)
    })
    .collect::<Vec<_>>();
    values.extend(assignment_fields(request));
    for proposal in body["proposals"].as_array().into_iter().flatten() {
        values.extend(proposal_fields(proposal));
    }
    if let Some(was_outdated) = body.get("was_outdated") {
        values.push(Field::SingleLine(
            "Was outdated",
            display_value(was_outdated),
        ));
    }
    Ok(Outcome::new(
        response,
        Fields::builder().values(values).build(),
    ))
}

fn assignment_fields(request: &Value) -> Vec<Field> {
    request["assignments"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|assignment| {
            let from = assignment["from"]["name"].as_str().unwrap_or("Unassigned");
            let to = assignment["to"]["name"].as_str().unwrap_or("Unassigned");
            Field::SingleLine(
                "Assignment",
                format!(
                    "{from} -> {to}: {} at {}",
                    display_value(&assignment["cause"]),
                    display_value(&assignment["at"])
                ),
            )
        })
        .collect()
}

async fn submit(space: &Space, body: &Value, digest: Option<&str>) -> Result<Outcome> {
    request(
        &space.session,
        (Method::POST, space.path(&["knowledge", "propose"])?),
        Some(&json!({"proposals": [body]})),
        digest,
    )
    .await
}

fn target(action: &str, entry: &str, version: i64) -> Value {
    let field = if is_knowledge_key(entry) {
        "target_key"
    } else {
        "target_path"
    };
    json!({"action": action, (field): entry, "version":version})
}

async fn approve(
    store: &Store,
    (supplied, person_request): (Option<String>, String),
    revision: i64,
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &person_request, REQUEST_GROUP)?;
    let failure = match decide(&space, &key, "approve", Some(&json!({"revision":revision}))).await {
        Ok(outcome) => return Ok(outcome),
        Err(failure) => failure,
    };
    if failure.body()[CODE] != "knowledge.proposal_out_of_date" {
        return Err(failure);
    }
    Err(failure.context(
        "Read the parent request and current entry, then revise the selected proposal with --proposal-id and reconciled changes before approving its new revision."
    ))
}

async fn reject(
    store: &Store,
    (supplied, person_request): (Option<String>, String),
    reason: String,
    revision: i64,
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &person_request, REQUEST_GROUP)?;
    decide(
        &space,
        &key,
        "decline",
        Some(&json!({"revision":revision,"reason":reason})),
    )
    .await
}

fn proposal_fields(proposal: &Value) -> Vec<Field> {
    [
        ("Proposal", "id"),
        ("Action", "action"),
        ("Status", "status"),
        ("Target", "target"),
        ("Proposed path", "new_path"),
        ("Proposed name", "new_name"),
        ("Clear name", "clear_name"),
        ("Proposed summary", "new_summary"),
        ("Content", "new_content"),
        ("Base version", "base_version"),
        ("Base path", "base_path"),
        ("Base name", "base_name"),
        ("Revision", "revision"),
        ("Outdated", "outdated"),
        ("Submitting agent", "requester_agent_name"),
        ("Rationale", "rationale"),
        ("Last revising agent", "reviser_agent_name"),
        ("Revised by", "revised_by"),
        ("Revised at", "revised_at"),
        ("Decided by", "decided_by"),
        ("Decided at", "decided_at"),
        ("Rejection reason", "reject_reason"),
        ("Decisions", "decisions"),
    ]
    .into_iter()
    .map(|(label, field)| {
        let value = person_request_field(proposal, field);
        if field == "new_content" {
            Field::Multiline(label, value)
        } else {
            Field::SingleLine(label, value)
        }
    })
    .collect()
}

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::{Space, qualified_space};
use crate::args::{ContentOptions, KnowledgeChanges, Page, PersonRequestCommand};
use crate::constants::{CLI_USAGE, CODE, REQUEST_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Field, Fields, Outcome};

use super::{Listing, content, display_field, display_value, list_page};

pub(super) async fn run(command: PersonRequestCommand, store: &Store) -> Result<Outcome> {
    let (space, key) = context(&command, store)?;
    match command {
        PersonRequestCommand::Approve { revision, .. } => approve(&space, &key, revision).await,
        PersonRequestCommand::Change { changes, .. } => {
            change(&space, target("change", &key), changes).await
        }
        PersonRequestCommand::Create {
            name,
            summary,
            content: source,
            ..
        } => create(&space, &name, &summary, source).await,
        PersonRequestCommand::Delete { .. } => submit(&space, &target("delete", &key), None).await,
        PersonRequestCommand::List {
            status,
            keyword,
            page,
            ..
        } => {
            list(
                &space,
                page,
                [
                    ("status", status.map(|status| status.as_str().to_owned())),
                    ("keyword", keyword),
                ],
            )
            .await
        }
        PersonRequestCommand::Reject {
            reason, revision, ..
        } => reject(&space, &key, reason, revision).await,
        PersonRequestCommand::Revise { changes, .. } => revise(&space, &key, changes).await,
        PersonRequestCommand::Show { .. } => show(&space, &key).await,
    }
}

const PERSON_REQUESTS: &str = "requests";

fn context(command: &PersonRequestCommand, store: &Store) -> Result<(Space, String)> {
    let (space, target) = match command {
        PersonRequestCommand::Approve {
            space,
            person_request,
            ..
        }
        | PersonRequestCommand::Reject {
            space,
            person_request,
            ..
        }
        | PersonRequestCommand::Revise {
            space,
            person_request,
            ..
        }
        | PersonRequestCommand::Show {
            space,
            person_request,
        } => (space.as_deref(), person_request),
        PersonRequestCommand::Change { space, entry, .. }
        | PersonRequestCommand::Delete { space, entry } => {
            if entry.contains('#')
                && !entry.split_once('#').is_some_and(|(prefix, key)| {
                    is_knowledge_key(key) && (prefix.is_empty() || qualified_space(prefix).is_ok())
                })
            {
                let supplied = space.as_deref().ok_or_else(|| {
                    Failure::local(CLI_USAGE, "Supply --space for an entry name.")
                })?;
                super::api_path(&[entry])?;
                return Ok((
                    Space::resolve(store, supplied, REQUEST_GROUP)?,
                    entry.clone(),
                ));
            }
            (space.as_deref(), entry)
        }
        PersonRequestCommand::Create { space, .. } | PersonRequestCommand::List { space, .. } => {
            return Ok((Space::resolve(store, space, REQUEST_GROUP)?, String::new()));
        }
    };
    Space::item(store, space, target, REQUEST_GROUP)
}

async fn change(space: &Space, mut body: Value, changes: KnowledgeChanges) -> Result<Outcome> {
    let (text, digest) = content::read(changes.content)?;
    for (field, value) in [
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    submit(space, &body, digest.as_deref()).await
}

async fn revise(space: &Space, key: &str, changes: KnowledgeChanges) -> Result<Outcome> {
    let (text, digest) = content::read(changes.content)?;
    let mut body = json!({});
    for (field, value) in [
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    request(
        space,
        (
            Method::POST,
            space.path(&[PERSON_REQUESTS, key, "revisions"])?,
        ),
        Some(&body),
        digest.as_deref(),
    )
    .await
}

async fn create(
    space: &Space,
    name: &str,
    summary: &str,
    source: ContentOptions,
) -> Result<Outcome> {
    let (text, digest) = content::read(source)?;
    let body = json!({
        "action": "create", "name": name, "summary": summary,
        "content": text,
    });
    submit(space, &body, digest.as_deref()).await
}

async fn decide(
    space: &Space,
    person_request: &str,
    action: &str,
    body: Option<&Value>,
) -> Result<Outcome> {
    request(
        space,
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
    space: &Space,
    page: Page,
    filters: [(&'static str, Option<String>); 2],
) -> Result<Outcome> {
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
            .columns(vec![
                "Key",
                "Action",
                "Status",
                "Outdated",
                "Target",
                "Proposed summary",
            ])
            .fields(vec![
                "key",
                "action",
                "status",
                "outdated",
                "target",
                "new_summary",
            ])
            .display_field(person_request_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn person_request_field(person_request: &Value, field: &str) -> String {
    if field != "target" {
        return display_field(person_request, field);
    }
    let target = &person_request["target"];
    if target.is_object() {
        format!(
            "{} {}",
            display_value(&target["key"]),
            display_value(&target["name"])
        )
    } else {
        display_value(&person_request["new_name"])
    }
}

async fn request(
    space: &Space,
    (method, path): (Method, String),
    body: Option<&Value>,
    digest: Option<&str>,
) -> Result<Outcome> {
    let body = Http::new()?
        .authorized_input(&space.session, (method, &path), body, digest)
        .await?;
    let mut values = [
        ("Key", "key"),
        ("Action", "action"),
        ("Status", "status"),
        ("Target", "target"),
        ("Proposed name", "new_name"),
        ("Proposed summary", "new_summary"),
        ("Content", "new_content"),
        ("Requested by", "requested_by"),
        ("Submitting agent", "requester_agent_name"),
        ("Source task", "from_task_key"),
        ("Created at", "created_at"),
        ("Base version", "base_version"),
        ("Base name", "base_name"),
        ("Revision", "revision"),
        ("Outdated", "outdated"),
        ("Last revising agent", "reviser_agent_name"),
        ("Revised by", "revised_by"),
        ("Revised at", "revised_at"),
        ("Decided by", "decided_by"),
        ("Decided at", "decided_at"),
        ("Rejection reason", "reject_reason"),
    ]
    .into_iter()
    .map(|(label, field)| {
        let value = person_request_field(&body, field);
        if field == "new_content" {
            Field::Multiline(label, value)
        } else {
            Field::SingleLine(label, value)
        }
    })
    .collect::<Vec<_>>();
    if let Some(was_outdated) = body.get("was_outdated") {
        values.push(Field::SingleLine(
            "Was outdated",
            display_value(was_outdated),
        ));
    }
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}

async fn show(space: &Space, person_request: &str) -> Result<Outcome> {
    request(
        space,
        (Method::GET, space.path(&[PERSON_REQUESTS, person_request])?),
        None,
        None,
    )
    .await
}

async fn submit(space: &Space, body: &Value, digest: Option<&str>) -> Result<Outcome> {
    request(
        space,
        (Method::POST, space.path(&["knowledge", "propose"])?),
        Some(body),
        digest,
    )
    .await
}

fn is_knowledge_key(entry: &str) -> bool {
    entry.strip_prefix("K-").is_some_and(|number| {
        number
            .parse::<i64>()
            .is_ok_and(|number| number > 0 && entry == format!("K-{number}"))
    }) || Uuid::parse_str(entry).is_ok()
}

fn target(action: &str, entry: &str) -> Value {
    let field = if is_knowledge_key(entry) {
        "target_key"
    } else {
        "target_name"
    };
    json!({"action": action, (field): entry})
}

async fn approve(space: &Space, key: &str, revision: i64) -> Result<Outcome> {
    let failure = match decide(space, key, "approve", Some(&json!({"revision":revision}))).await {
        Ok(outcome) => return Ok(outcome),
        Err(failure) => failure,
    };
    if failure.body()[CODE] != "knowledge.proposal_out_of_date" {
        return Err(failure);
    }
    let arguments = format!("{} --space {}", output::shell_word(key), space.argument());
    let next_step = if requester_is_caller(space, key).await.unwrap_or(false) {
        format!(
            "Read the current entry, reconcile your proposal, then run `lorebay request revise {arguments}` with the reconciled changes."
        )
    } else {
        "Ask the requester or their agent to revise the request against the current entry."
            .to_owned()
    };
    Err(failure.context(&format!(
        "{next_step} Then run `lorebay request show {arguments}` and approve the revision it returns."
    )))
}

async fn requester_is_caller(space: &Space, key: &str) -> Result<bool> {
    let http = Http::new()?;
    let request = http
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[PERSON_REQUESTS, key])?,
            None,
        )
        .await?;
    let space = http
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    Ok(request["requested_by"]
        .as_str()
        .zip(space["caller_person"].as_str())
        .is_some_and(|(requester, caller)| requester == caller))
}

async fn reject(space: &Space, key: &str, reason: String, revision: i64) -> Result<Outcome> {
    decide(
        space,
        key,
        "decline",
        Some(&json!({"revision":revision,"reason":reason})),
    )
    .await
}

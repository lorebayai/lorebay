use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::{
    ContentOptions, DeclineReason, KnowledgeCommand as Command, KnowledgeEdits, Page,
};
use crate::constants::{CLI_USAGE, DESTINATION, KNOWLEDGE_GROUP};
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Field, Fields, Outcome, Table};
use crate::writes::WriteKey;

use super::records::{self, RecordKind};
use super::{
    AgentReader, Listing, content, display_field, display_value, knowledge_proposals,
    knowledge_rules, list_page, next_page, read_page,
};

pub(super) async fn run(command: Command, store: &Store) -> Result<Outcome> {
    match command {
        Command::Approve {
            space,
            proposal,
            hash,
            no_wait,
        } => approve_proposal(store, (space, proposal), (hash, no_wait)).await,
        Command::Decline {
            space,
            proposal,
            reason,
            duplicate_of,
            text,
            hash,
        } => decline_proposal(store, (space, proposal), hash, (reason, duplicate_of, text)).await,
        Command::Dismiss { space, proposal } => {
            let (space, id, _) =
                knowledge_proposals::named(store, space.as_deref(), &proposal).await?;
            decide_proposal(&space, &id, "dismiss", json!({})).await
        }
        Command::Proposals(options) => knowledge_proposals::list(store, options).await,
        command => run_entry_command(command, store).await,
    }
}

async fn run_entry_command(command: Command, store: &Store) -> Result<Outcome> {
    match command {
        Command::Edit {
            space,
            entry,
            changes,
            version,
        } => change(store, space.as_deref(), &entry, changes, version).await,
        Command::Write {
            space,
            path,
            name,
            summary,
            content: source,
        } => create(store, space.as_deref(), (path, name), summary, source).await,
        Command::Remove {
            space,
            entry,
            yes,
            version,
        } => delete_entry(store, space.as_deref(), &entry, version, yes).await,
        Command::History { space, entry, page } => history(store, (space, entry), page).await,
        Command::List {
            space,
            folder,
            page,
        } => list(store, space.as_deref(), page, folder).await,
        Command::Restore {
            space,
            entry,
            version,
        } => restore(store, space.as_deref(), &entry, version).await,
        Command::Move { space, entry, to } => move_entry(store, space, entry, to).await,
        Command::Rule {
            space,
            entry,
            version,
            rule,
        } => mark_rule(store, space.as_deref(), &entry, version, rule).await,
        Command::Rules { space, page } => {
            knowledge_rules::list(store, space.as_deref(), page).await
        }
        Command::Show {
            space,
            entry,
            version,
        } => show(store, space.as_deref(), &entry, version).await,
        Command::Approve { .. }
        | Command::Decline { .. }
        | Command::Dismiss { .. }
        | Command::Proposals(_) => Err(Failure::local(CLI_USAGE, "Unexpected knowledge command.")),
    }
}

pub(super) async fn entry_named(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    group: &str,
) -> Result<(Space, String, Option<i64>)> {
    let named = records::named(store, supplied, entry, RecordKind::Entry).await?;
    // A decoded address path can contain a literal '#'.
    let (space, entry) = match named.space.as_deref() {
        Some(space) if named.item != entry => (Space::resolve(store, space, group)?, named.item),
        _ => Space::knowledge(store, named.space.as_deref(), &named.item, group)?,
    };
    Ok((space, entry, named.revision))
}

pub(super) async fn read(space: &Space, entry: &str, version: Option<i64>) -> Result<Outcome> {
    let mut path = space.knowledge_path(entry, None)?;
    if let Some(version) = version {
        path.push_str(&format!("?r={version}"));
    }
    request(space, (Method::GET, path), None, None).await
}

async fn change(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    changes: KnowledgeEdits,
    version: i64,
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let (text, digest) = content::read(changes.content)?;
    let mut body = json!({"version":version});
    for (name, value) in [
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[name] = json!(value);
        }
    }
    request(
        &space,
        (Method::PATCH, space.knowledge_path(&entry, None)?),
        Some(&body),
        digest.as_deref(),
    )
    .await
}

async fn create(
    store: &Store,
    supplied: Option<&str>,
    (path, name): (String, Option<String>),
    summary: String,
    source: ContentOptions,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP)?;
    let (text, digest) = content::read(source)?;
    request(
        &space,
        (Method::POST, space.path(&[KNOWLEDGE_GROUP])?),
        Some(&json!({"path":path,"name":name,"summary":summary,"content":text})),
        digest.as_deref(),
    )
    .await
}

async fn delete_entry(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: i64,
    yes: bool,
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    if !yes {
        output::confirm(
            "Remove",
            &format!("knowledge entry {entry} in {}", space.slug),
        )?;
    }
    request(
        &space,
        (
            Method::DELETE,
            format!("{}?version={version}", space.knowledge_path(&entry, None)?),
        ),
        None,
        None,
    )
    .await
}

async fn restore(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: i64,
) -> Result<Outcome> {
    versioned_request(store, supplied, entry, ("restore", json!({"from":version}))).await
}

async fn versioned_request(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    (operation, mut body): (&str, Value),
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let http = Http::new()?;
    let write = WriteKey::begin(store, &space.session.sign_in, None).await?;
    let result = async {
        let target = match write.target(store).await? {
            Some(target) => target,
            None => {
                let current = http
                    .authorized(
                        &space.session,
                        Method::GET,
                        &space.knowledge_path(&entry, None)?,
                        None,
                    )
                    .await?;
                if current["state"] == "proposed" && current["version"].is_null() {
                    return Err(Failure::not_found());
                }
                let id = current["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .ok_or_else(invalid_response)?;
                let version = current["version"]
                    .as_i64()
                    .filter(|version| *version > 0)
                    .ok_or_else(invalid_response)?;
                write
                    .bind_target(
                        store,
                        WriteTarget::builder().id(id).version(Some(version)).build(),
                    )
                    .await?
            }
        };
        body["version"] = json!(target.version);
        http.authorized_write(
            &space.session,
            (
                Method::POST,
                &space.knowledge_path(&target.id.to_string(), Some(operation))?,
            ),
            &body,
            &write,
        )
        .await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    let reader = AgentReader::from_session(&space.session);
    result.map(|body| entry_outcome(&reader, body))
}

async fn mark_rule(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: i64,
    rule: bool,
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    request(
        &space,
        (Method::POST, space.knowledge_path(&entry, Some("rule"))?),
        Some(&json!({"version":version,"rule":rule})),
        None,
    )
    .await
}

async fn show(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: Option<i64>,
) -> Result<Outcome> {
    let (space, entry, revision) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    if let (Some(revision), Some(version)) = (revision, version)
        && revision != version
    {
        return Err(Failure::local(
            CLI_USAGE,
            format!("The link names version {revision}, and --version names {version}."),
        ));
    }
    read(&space, &entry, version.or(revision)).await
}

async fn history(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    page: Page,
) -> Result<Outcome> {
    let (space, entry, _) =
        entry_named(store, supplied.as_deref(), &entry, KNOWLEDGE_GROUP).await?;
    let listing = Listing::builder()
        .path(space.knowledge_path(&entry, Some("history"))?)
        .command(format!(
            "knowledge history {} --space {}",
            output::shell_word(&entry),
            space.argument()
        ))
        .columns(vec![
            "Version",
            "Kind",
            "Written by",
            "Approved by",
            "At",
            "Request",
        ])
        .fields(vec![
            "version",
            "kind",
            "written_by",
            "approved_by",
            "at",
            "request_key",
        ])
        .build();
    let body = read_page(&space.session, &page, &listing).await?;
    let reader = AgentReader::from_session(&space.session);
    let items = body["items"]
        .as_array()
        .ok_or_else(invalid_response)?
        .clone();
    let rows = items
        .iter()
        .map(|item| {
            listing
                .fields
                .iter()
                .map(|field| version_field(&reader, item, field))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut outcome = Outcome::list(
        items,
        Table::builder()
            .columns(listing.columns)
            .rows(rows)
            .build(),
    );
    outcome.delivery = output::extract_delivery(&body);
    outcome.next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    Ok(outcome)
}

async fn list(
    store: &Store,
    supplied: Option<&str>,
    page: Page,
    folder: Option<String>,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP)?;
    let mut command = "knowledge list".to_owned();
    let query = folder
        .into_iter()
        .map(|folder| {
            command.push_str(&format!(" {}", output::shell_word(&folder)));
            ("prefix", folder)
        })
        .collect::<Vec<_>>();
    command.push_str(&format!(" --space {}", space.argument()));
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[KNOWLEDGE_GROUP])?)
            .command(command)
            .query(query)
            .columns(vec!["Path", "Name", "Key", "Summary"])
            .fields(vec!["path", "name", "key", "summary"])
            .build(),
    )
    .await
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
    let reader = AgentReader::from_session(&space.session);
    Ok(entry_outcome(&reader, body))
}

fn entry_outcome(reader: &AgentReader, body: Value) -> Outcome {
    if body.get("requests").is_some() {
        return super::person_requests::request_outcome(reader, body);
    }
    // The API reports a removed entry as in force, so the text output says it from `kind`.
    let removed = body["kind"] == "deletion";
    let values: Vec<_> = [
        ("Path", "path"),
        ("Name", "name"),
        ("Key", "key"),
        ("State", "state"),
        ("Rule", "rule"),
        ("Version", "version"),
        ("Kind", "kind"),
        ("Summary", "summary"),
        ("Content", "content"),
        ("Written by", "written_by"),
        ("Approved by", "approved_by"),
        ("At", "at"),
    ]
    .into_iter()
    .filter(|(_, field)| !removed || !matches!(*field, "rule" | "written_by"))
    .filter_map(|(label, field)| {
        let label = match field {
            "approved_by" if removed => "Removed by",
            "at" if removed => "Removed at",
            _ => label,
        };
        let value = match field {
            "state" if removed => "Removed".to_owned(),
            "approved_by" if removed => remover(&body),
            field => version_field(reader, &body, field),
        };
        // A version written directly has no approver, and a reversal no writer.
        if value.is_empty() && matches!(field, "written_by" | "approved_by") {
            None
        } else if field == "content" {
            Some(Field::Multiline(label, value))
        } else {
            Some(Field::SingleLine(label, value))
        }
    })
    .collect();
    let mut outcome = Outcome::new(body.clone(), Fields::builder().values(values).build());
    for field in ["effect", "rule_notice"] {
        if let Some(line) = body[field].as_str() {
            outcome = outcome.with_human_footer(line.to_owned());
        }
    }
    outcome
}

/// Reads a field of an entry or a History version, whose writer and approver sit in `provenance`.
fn version_field(reader: &AgentReader, body: &Value, field: &str) -> String {
    let provenance = &body["provenance"];
    match field {
        "written_by" => {
            let writer = &provenance["written_by"];
            let person_id = writer["person"]["id"].as_str();
            let person = display_value(&writer["person"]["name"]);
            match writer["agent"]["name"].as_str() {
                Some(agent) => reader.name(agent, person_id, Some(&person)),
                None => person,
            }
        }
        "approved_by" => {
            let approver = display_value(&provenance["approved_by"]["name"]);
            match provenance["channel"].as_str() {
                Some(channel) => format!("{approver}, {channel}"),
                None => approver,
            }
        }
        "at" => display_value(&provenance["at"]),
        field => display_field(body, field),
    }
}

/// Who removed an entry: its approver, or whoever removed it directly.
fn remover(body: &Value) -> String {
    let provenance = &body["provenance"];
    let person = provenance["approved_by"]["name"]
        .as_str()
        .or_else(|| provenance["written_by"]["person"]["name"].as_str());
    person.unwrap_or_default().to_owned()
}

async fn approve_proposal(
    store: &Store,
    (supplied, proposal): (Option<String>, String),
    (hash, no_wait): (String, bool),
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &proposal, KNOWLEDGE_GROUP)?;
    let path = space.path(&["knowledge", "proposals", &key, "approve"])?;
    let body = json!({"hash":hash});
    let response = Http::new()?
        .authorized(&space.session, Method::POST, &path, Some(&body))
        .await
        .map_err(super::person_requests::outdated_guidance)?;
    if response[DESTINATION].is_string() {
        let id = Uuid::parse_str(&key).map_err(|_| invalid_response())?;
        let session = &space.session;
        return super::person_requests::hand_off_step_up(session, response, id, no_wait).await;
    }
    let reader = AgentReader::from_session(&space.session);
    Ok(super::person_requests::request_outcome(&reader, response))
}

async fn decline_proposal(
    store: &Store,
    (supplied, proposal): (Option<String>, String),
    hash: String,
    (reason, duplicate_of, text): (Option<DeclineReason>, Option<String>, Option<String>),
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &proposal, KNOWLEDGE_GROUP)?;
    let mut body = json!({"hash":hash});
    for (field, value) in [
        ("reason", reason.map(|r| r.as_str().to_owned())),
        ("duplicate_of", duplicate_of),
        ("text", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    decide_proposal(&space, &key, "decline", body).await
}

async fn decide_proposal(
    space: &Space,
    proposal: &str,
    action: &str,
    body: Value,
) -> Result<Outcome> {
    super::person_requests::request(
        &space.session,
        (
            Method::POST,
            space.path(&["knowledge", "proposals", proposal, action])?,
        ),
        Some(&body),
        None,
    )
    .await
}

async fn move_entry(
    store: &Store,
    space: Option<String>,
    entry: String,
    to: String,
) -> Result<Outcome> {
    versioned_request(store, space.as_deref(), &entry, ("move", json!({"to":to}))).await
}

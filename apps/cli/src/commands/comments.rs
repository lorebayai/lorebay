use std::io::{self, IsTerminal};

use chrono::{DateTime, Local};
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::agent_shell;
use crate::args::{CommentCommand, OutputMode, Page};
use crate::commands::unsupported;
use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, CLI_USAGE, COMMENT_GROUP, COMMENTS_SURFACE, FILE_GROUP,
    KNOWLEDGE_GROUP, TASK_GROUP, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::links::{self, Given, Link};
use crate::output::{self, Outcome, Render};
use crate::writes::WriteKey;

use super::records::{self, RecordKind, Target};
use super::{Listing, agent_files, next_page, read_page, shown_of_total, space_members};

const COMMENTS: &str = "comments";

struct Record {
    space: Space,
    path: String,
    label: String,
    kept: bool,
    /// The entry revision an address names, for a new comment.
    version: Option<i64>,
}

impl Record {
    // The read names the space, whose slug another space can take before the next request.
    fn read(mut space: Space, collection: &[&str], body: &Value, label: String) -> Result<Self> {
        let kept = space.id.is_some();
        space.id = Some(required_text(&body["space"], "id")?.to_owned());
        let path = space.path(collection)?;
        Ok(Self {
            space,
            path,
            label,
            kept,
            version: None,
        })
    }

    fn path(&self, tail: &str) -> String {
        format!("{}/{COMMENTS}{tail}", self.path)
    }

    /// The record this write was first sent for, so a resend can't reach another.
    async fn bound(self, write: &WriteKey) -> Result<Self> {
        let space = self.space.id.as_deref().unwrap_or_default();
        let target = WriteTarget::builder()
            .id(Uuid::parse_str(space).map_err(|_| invalid_response())?)
            .path(Some(self.path.clone()))
            .label(Some(self.label.clone()))
            .build();
        let kept = write.bind_target(&self.space.session.store, target).await?;
        Ok(Self {
            path: kept.path.unwrap_or(self.path),
            label: kept.label.unwrap_or(self.label),
            space: self.space,
            kept: self.kept,
            version: self.version,
        })
    }
}

pub(super) async fn run(
    command: CommentCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, COMMENT_GROUP).await;
    }
    match command {
        CommentCommand::List {
            space,
            record,
            page,
        } => list(store, space.as_deref(), &record, page).await,
        CommentCommand::Add {
            space,
            record,
            body,
            reply_to,
        } => {
            let record = resolve(store, space.as_deref(), &record).await?;
            let mut request = json!({"body": body});
            if let Some(reply_to) = reply_to {
                request["reply_to"] = json!(reply_to);
            }
            if let Some(version) = record.version {
                request["version"] = json!(version);
            }
            let call = (Method::POST, String::new());
            write(record, call, Some(&request), ("Added", None)).await
        }
        CommentCommand::Edit {
            space,
            record,
            comment,
            body,
        } => {
            let record = resolve(store, space.as_deref(), &record).await?;
            let call = (Method::PATCH, format!("/{comment}"));
            let request = json!({"body": body});
            write(record, call, Some(&request), ("Edited", Some(comment))).await
        }
        CommentCommand::Delete {
            space,
            record,
            comment,
        } => {
            let record = resolve(store, space.as_deref(), &record).await?;
            let call = (Method::DELETE, format!("/{comment}"));
            write(record, call, None, ("Deleted", Some(comment))).await
        }
        CommentCommand::Remove {
            space,
            record,
            comment,
            yes,
        } => remove(store, space.as_deref(), (&record, comment), (yes, mode)).await,
    }
}

async fn write(
    record: Record,
    (method, tail): (Method, String),
    request: Option<&Value>,
    (done, number): (&str, Option<i64>),
) -> Result<Outcome> {
    let session = record.space.session.clone();
    let key = WriteKey::begin_with_target(&session.store, &session.sign_in).await?;
    let result = async {
        let record = record.bound(&key).await?;
        let call = (method, &*record.path(&tail));
        let body = Http::new()?
            .authorized_keyed(&session, call, request, &key)
            .await?;
        let number = number
            .or_else(|| body["comment"]["number"].as_i64())
            .ok_or_else(invalid_response)?;
        let sentence = format!("{done} comment {number} on {}.", record.label);
        Ok(Outcome::sentence(body, sentence))
    }
    .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    key.finish(&session.store, exit).await?;
    result
}

async fn list(store: &Store, supplied: Option<&str>, input: &str, page: Page) -> Result<Outcome> {
    let record = resolve(store, supplied, input).await?;
    let mut command = format!("comment list {}", output::shell_word(input));
    if let Some(space) = supplied {
        command.push_str(&format!(" --space {}", output::shell_word(space)));
    } else if record.kept {
        // The kept space can change before the next page is read.
        command.push_str(&format!(" --space {}", record.space.argument()));
    }
    let listing = Listing::builder()
        .path(record.path(""))
        .command(command)
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let body = read_page(&record.space.session, &page, &listing).await?;
    let items = body["items"]
        .as_array()
        .ok_or_else(invalid_response)?
        .clone();
    let shown = items.len();
    let mut outcome = Outcome::list(items.clone(), Thread(items));
    outcome.next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    let total = body["count"].as_u64().filter(|total| *total > shown as u64);
    if let (Some(total), true) = (total, outcome.next.is_some()) {
        outcome = outcome.with_human_footer(shown_of_total(None, shown, total));
    }
    Ok(outcome)
}

async fn remove(
    store: &Store,
    supplied: Option<&str>,
    (input, comment): (&str, i64),
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    if !yes && !io::stdin().is_terminal() {
        return Err(Failure::local(
            CLI_CANCELLED,
            "This needs confirming. Run it again with --yes.",
        ));
    }
    let record = resolve(store, supplied, input).await?;
    let session = record.space.session.clone();
    let key = WriteKey::begin_with_target(&session.store, &session.sign_in).await?;
    let result = async {
        let path = record.path(&format!("/{comment}/text"));
        if key.target(&session.store).await?.is_none() {
            confirm_removal(&session, &path, (yes, mode)).await?;
        }
        let record = record.bound(&key).await?;
        let path = record.path(&format!("/{comment}/text"));
        let confirmed = json!({"confirm": true});
        let call = (Method::DELETE, path.as_str());
        let body = Http::new()?
            .authorized_keyed(&session, call, Some(&confirmed), &key)
            .await?;
        let sentence = format!("Removed the text of comment {comment} on {}.", record.label);
        Ok(Outcome::sentence(body, sentence))
    }
    .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    key.finish(&session.store, exit).await?;
    result
}

async fn confirm_removal(
    session: &Session,
    path: &str,
    (yes, mode): (bool, OutputMode),
) -> Result<()> {
    let unconfirmed = json!({"confirm": false});
    let preview = match Http::new()?
        .authorized_without_key(session, Method::DELETE, path, Some(&unconfirmed))
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            body["preview"].clone()
        }
        Err(error) => return Err(error),
        Ok(_) => {
            return Err(Failure::local(
                CLI_CONNECTION,
                "The server did not return a confirmation preview.",
            ));
        }
    };
    space_members::print_preview(&preview, mode, yes)?;
    if !yes {
        output::confirm("Remove", "this comment's text").map_err(|error| {
            if matches!(mode, OutputMode::Json) {
                error.local_with_preview(preview)
            } else {
                error
            }
        })?;
    }
    Ok(())
}

async fn resolve(store: &Store, supplied: Option<&str>, input: &str) -> Result<Record> {
    // A Knowledge address also ends in `/K-n`, so the suffix counts only after a request.
    let kind = match input.rsplit_once('/') {
        Some((request, key))
            if records::canonical_key(key, 'K').is_some()
                && matches!(kind_of(store, request, false), Ok(RecordKind::Request)) =>
        {
            RecordKind::Request
        }
        _ => kind_of(store, input, supplied.is_some())?,
    };
    if kind == RecordKind::Request {
        return proposal(store, supplied, input).await;
    }
    let named = records::named(store, supplied, input, kind).await?;
    let space = named.space.as_deref();
    let record = match kind {
        RecordKind::Task => task_result(store, space, &named.item).await,
        RecordKind::File => file(store, space, &named.item).await,
        _ => entry(store, space, &named.item).await,
    }?;
    Ok(Record {
        version: named.revision,
        ..record
    })
}

// A resend keeps its first record, which may since have moved from where it was named.
async fn saved(space: &Space) -> Result<Option<Record>> {
    let session = &space.session;
    let target = WriteKey::saved_target(&session.store, &session.sign_in).await?;
    Ok(target.and_then(|target| {
        let mut space = space.clone();
        space.id = Some(target.id.to_string());
        Some(Record {
            space,
            path: target.path?,
            label: target.label?,
            kept: false,
            version: None,
        })
    }))
}

// Checked on the record's own sign-in: the device may hold sign-ins for several namespaces.
fn require_comments(space: &Space) -> Result<()> {
    if !space.session.sign_in.lists(COMMENTS_SURFACE) {
        return Err(unsupported(&[COMMENT_GROUP.to_owned()]));
    }
    Ok(())
}

async fn proposal(store: &Store, supplied: Option<&str>, input: &str) -> Result<Record> {
    let (request, entry) = match input.rsplit_once('/') {
        Some((request, key)) => match records::canonical_key(key, 'K') {
            Some(key) => (request, Some(key)),
            None => (input, None),
        },
        None => (input, None),
    };
    let named = records::named(store, supplied, request, RecordKind::Request).await?;
    // A request outside every space proposes no Knowledge.
    if named.space.is_none() && Uuid::parse_str(&named.item).is_ok() {
        return Err(not_offered());
    }
    let (space, key) = Space::item(store, named.space.as_deref(), &named.item, KNOWLEDGE_GROUP)?;
    require_comments(&space)?;
    if let Some(record) = saved(&space).await? {
        return Ok(record);
    }
    let body = read(&space, &space.path(&["requests", &key])?).await?;
    let proposal = one_proposal(&body, entry.as_deref())?;
    let id = required_text(proposal, "id")?;
    let label = format!(
        "the change to {}",
        output::safe(required_text(&proposal["target"], "key")?)
    );
    Record::read(space, &[KNOWLEDGE_GROUP, "proposals", id], &body, label)
}

fn one_proposal<'a>(request: &'a Value, entry: Option<&str>) -> Result<&'a Value> {
    let proposals = request["proposals"]
        .as_array()
        .ok_or_else(invalid_response)?;
    if proposals.is_empty() {
        return Err(not_offered());
    }
    let matching: Vec<_> = proposals
        .iter()
        .filter(|proposal| entry.is_none_or(|key| proposal["target"]["key"] == key))
        .collect();
    match matching.as_slice() {
        [] => Err(Failure::not_found()),
        [only] => Ok(only),
        several => {
            let request = request["key"].as_str().unwrap_or_default();
            let choices: Vec<_> = several
                .iter()
                .filter_map(|proposal| proposal["target"]["key"].as_str())
                .map(|key| output::safe(&format!("{request}/{key}")))
                .collect();
            let detail = format!(
                "The request holds several changes; name one: {}.",
                choices.join(", ")
            );
            Err(Failure::local(CLI_USAGE, detail))
        }
    }
}

async fn read(space: &Space, path: &str) -> Result<Value> {
    Http::new()?
        .authorized(&space.session, Method::GET, path, None)
        .await
}

async fn task_result(store: &Store, supplied: Option<&str>, item: &str) -> Result<Record> {
    let (space, task) = Space::item(store, supplied, item, TASK_GROUP)?;
    require_comments(&space)?;
    if let Some(record) = saved(&space).await? {
        return Ok(record);
    }
    let task = records::canonical_key(&task, 'T').unwrap_or(task);
    let body = read(&space, &space.path(&[TASKS_PATH, &task])?).await?;
    let key = required_text(&body, "key")?;
    let label = format!("{}'s result", output::safe(key));
    Record::read(space, &[TASKS_PATH, key], &body, label)
}

async fn file(store: &Store, supplied: Option<&str>, item: &str) -> Result<Record> {
    // A task's file address names its space, and `T-n/name` isn't a key to look up in one.
    let (space, item) = match (supplied, item.split_once('/')) {
        (Some(space), Some((task, _))) if records::canonical_key(task, 'T').is_some() => {
            (Space::resolve(store, space, FILE_GROUP)?, item.to_owned())
        }
        _ => Space::item(store, supplied, item, FILE_GROUP)?,
    };
    require_comments(&space)?;
    if let Some(record) = saved(&space).await? {
        return Ok(record);
    }
    let file = match item.split_once('/') {
        Some((task, name)) => {
            let task = records::canonical_key(task, 'T').ok_or_else(Failure::not_found)?;
            agent_files::only_file_id_on_task(&space, &task, name).await?
        }
        None => item,
    };
    let body = read(&space, &space.path(&[FILES_PATH, &file])?).await?;
    let label = body["name"]
        .as_str()
        .or_else(|| body["title"].as_str())
        .or_else(|| body["link"]["address"].as_str())
        .ok_or_else(invalid_response)?;
    let id = required_text(&body, "id")?;
    Record::read(space, &[FILES_PATH, id], &body, output::safe(label))
}

async fn entry(store: &Store, supplied: Option<&str>, item: &str) -> Result<Record> {
    let (space, entry) = Space::knowledge(store, supplied, item, KNOWLEDGE_GROUP)?;
    require_comments(&space)?;
    if let Some(record) = saved(&space).await? {
        return Ok(record);
    }
    let body = read(&space, &space.knowledge_path(&entry, None)?).await?;
    // A folder lists its entries instead of being one.
    if body["items"].is_array() {
        return Err(Failure::not_found());
    }
    let key = required_text(&body, "key")?;
    Record::read(space, &[KNOWLEDGE_GROUP, key], &body, output::safe(key))
}

const FILES_PATH: &str = "files";
const TASKS_PATH: &str = "tasks";

/// Reads which kind of record the argument names, without calling the server.
fn kind_of(store: &Store, input: &str, in_space: bool) -> Result<RecordKind> {
    let given = if !input.contains("://")
        && (in_space
            || !input.contains('/')
            || input.contains('#') && records::is_qualified_reference(input))
    {
        Given::Reference(input)
    } else {
        links::given(input)?
    };
    let Given::Link { raw, url } = given else {
        return reference_kind(input, in_space);
    };
    match links::on_server(store, raw, &url, None)?.1 {
        Link::Short(short) => match short.kind.as_str() {
            "f" => Ok(RecordKind::File),
            "k" => Ok(RecordKind::Entry),
            "r" => Ok(RecordKind::Request),
            "t" => Ok(RecordKind::Task),
            _ => Err(not_offered()),
        },
        Link::Address(address) => {
            if records::request_key(&address.query)?.is_some() {
                return Ok(RecordKind::Request);
            }
            let parts: Vec<_> = address.segments.iter().map(String::as_str).collect();
            match records::target(records::address_parts(&parts)?.2)? {
                Target::File(_) | Target::TaskFile { .. } => Ok(RecordKind::File),
                Target::Knowledge(_) => Ok(RecordKind::Entry),
                Target::Request(_) => Ok(RecordKind::Request),
                Target::Task(_) => Ok(RecordKind::Task),
                _ => Err(not_offered()),
            }
        }
    }
}

fn reference_kind(input: &str, in_space: bool) -> Result<RecordKind> {
    let key = input.rsplit_once('#').map_or(input, |(_, key)| key);
    if let Some((task, _)) = key.split_once('/')
        && records::canonical_key(task, 'T').is_some()
    {
        return Ok(RecordKind::File);
    }
    let is = |letter| records::canonical_key(key, letter).is_some();
    if is('T') || records::is_task_id(key) {
        Ok(RecordKind::Task)
    } else if is('F') {
        Ok(RecordKind::File)
    } else if is('K') {
        Ok(RecordKind::Entry)
    } else if is('R') {
        Ok(RecordKind::Request)
    } else if is('G') || is('C') {
        Err(not_offered())
    } else if in_space && Uuid::parse_str(key).is_err() {
        // With a space named, anything else is an entry's path.
        Ok(RecordKind::Entry)
    } else {
        let hint = if Uuid::parse_str(key).is_ok() {
            "An ID alone doesn't say what it names."
        } else {
            "This names no record."
        };
        Err(Failure::local(
            CLI_USAGE,
            format!("{hint} Give the record's key, address or short link."),
        ))
    }
}

fn not_offered() -> Failure {
    Failure::server(json!({
        "code": "comment.not_offered",
        "detail": "Comments go on files, Knowledge entries and proposals, and task results.",
        "exit_code": 2,
    }))
}

#[derive(Debug)]
struct Thread(Vec<Value>);

impl Render for Thread {
    fn human(&self) -> String {
        if self.0.is_empty() {
            return "No comments.".to_owned();
        }
        self.0.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

fn line(comment: &Value) -> String {
    let indent = if comment["thread"].is_null() {
        ""
    } else {
        "  "
    };
    let number = &comment["number"];
    if comment["state"] == "deleted" {
        return format!("{indent}{number} · Comment deleted");
    }
    let mut parts = vec![
        number.to_string(),
        name(&comment["author"]),
        local_time(&comment["created_at"], "%b %-d, %H:%M"),
    ];
    if comment["version"]["is_latest"] == false {
        parts.push(format!("on v{}", comment["version"]["number"]));
    }
    if comment["state"] == "text_removed" {
        parts.push(format!("removed by {}", name(&comment["removed_by"])));
        parts.push(local_time(&comment["removed_at"], "%b %-d"));
    } else {
        let mut body = comment["body"].as_str().unwrap_or_default().to_owned();
        for mention in comment["mentions"].as_array().into_iter().flatten() {
            if let (Some(id), Some(username)) =
                (mention["id"].as_str(), mention["username"].as_str())
            {
                body = body.replace(&format!("@{{person:{id}}}"), &format!("@{username}"));
            }
        }
        parts.push(output::multiline(&body).replace('\n', &format!("\n{indent}  ")));
    }
    format!("{indent}{}", parts.join(" · "))
}

fn name(person: &Value) -> String {
    output::safe(person["name"].as_str().unwrap_or_default())
}

fn local_time(value: &Value, format: &str) -> String {
    let raw = value.as_str().unwrap_or_default();
    DateTime::parse_from_rfc3339(raw).map_or_else(
        |_| output::safe(raw),
        |time| time.with_timezone(&Local).format(format).to_string(),
    )
}

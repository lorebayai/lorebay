use std::path::Path;

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::{
    ContentOptions, DeclineReason, KnowledgeApprovalChanges, KnowledgeCommand as Command,
    KnowledgeEdits, OutputMode, Page,
};
use crate::constants::{CLI_USAGE, DESTINATION, KNOWLEDGE_GROUP};
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Field, Fields, Outcome};
use crate::writes::WriteKey;

use super::not_me;
use super::records::{self, RecordKind};
use super::uploads::{check_upload_path, complete_upload, file_start_body, prepare_upload};
use super::{
    Listing, content, display_field, display_time, display_value, knowledge_health,
    knowledge_proposals, knowledge_rules, list_page, spaces,
};

pub(super) async fn run(command: Command, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        Command::Approve {
            space,
            proposal,
            hash,
            no_wait,
            changes,
        } => approve_proposal(store, (space, proposal), (hash, no_wait, mode), changes).await,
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
        Command::Erase {
            space,
            entry,
            version,
            proposal,
            name,
            yes,
            confirmation,
        } => {
            super::knowledge_erase::erase(
                store,
                (space, entry, proposal),
                (version, name),
                (yes, confirmation, mode),
            )
            .await
        }
        Command::Proposals(options) => knowledge_proposals::list(store, options).await,
        Command::History { .. }
        | Command::List { .. }
        | Command::Rules { .. }
        | Command::Show { .. } => run_read_command(command, store, mode).await,
        Command::Health { .. }
        | Command::NotMe { .. }
        | Command::Reads { .. }
        | Command::ReviewDate { .. }
        | Command::UpToDate { .. } => run_health_command(command, store, mode).await,
        command => run_entry_command(command, store).await,
    }
}

async fn run_health_command(command: Command, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        Command::Health {
            space,
            flag,
            folder,
            limit,
            cursor,
            page,
        } => {
            knowledge_health::health(
                store,
                space.as_deref(),
                (flag, folder),
                (limit, cursor, page),
            )
            .await
        }
        Command::NotMe {
            space,
            entry,
            version,
            mark,
            yes,
        } => not_me::knowledge(store, (space, entry), (version, mark), (yes, mode)).await,
        Command::Reads { space } => knowledge_health::reads(store, space.as_deref()).await,
        Command::ReviewDate {
            space,
            entry,
            on,
            clear,
        } => {
            let date = if clear { None } else { on };
            knowledge_health::review_date(store, space.as_deref(), &entry, date).await
        }
        Command::UpToDate {
            space,
            entry,
            version,
            quote,
        } => knowledge_health::up_to_date(store, space.as_deref(), &entry, (version, quote)).await,
        _ => Err(Failure::local(CLI_USAGE, "Unexpected knowledge command.")),
    }
}

async fn run_read_command(command: Command, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        Command::History { space, entry, page } => history(store, (space, entry), page).await,
        Command::List {
            space,
            folder,
            keyword,
            page,
        } => list(store, space.as_deref(), page, (folder, keyword), mode).await,
        Command::Rules { space, page } => {
            knowledge_rules::list(store, space.as_deref(), page).await
        }
        Command::Show {
            space,
            entry,
            version,
        } => show(store, space.as_deref(), &entry, version).await,
        _ => Err(Failure::local(CLI_USAGE, "Unexpected knowledge command.")),
    }
}

async fn run_entry_command(command: Command, store: &Store) -> Result<Outcome> {
    match command {
        Command::Attach { space, entry, file } => {
            attach(store, space.as_deref(), &entry, &file).await
        }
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
        Command::Approve { .. }
        | Command::Decline { .. }
        | Command::Erase { .. }
        | Command::Dismiss { .. }
        | Command::Health { .. }
        | Command::History { .. }
        | Command::List { .. }
        | Command::NotMe { .. }
        | Command::Proposals(_)
        | Command::Reads { .. }
        | Command::ReviewDate { .. }
        | Command::Rules { .. }
        | Command::Show { .. }
        | Command::UpToDate { .. } => {
            Err(Failure::local(CLI_USAGE, "Unexpected knowledge command."))
        }
    }
}

pub(super) async fn entry_named(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    group: &str,
) -> Result<(Space, String, Option<i64>)> {
    let named = records::named(store, supplied, entry, RecordKind::Entry).await?;
    let store = &named.store;
    // A decoded address path can contain a literal '#'.
    let (space, entry) = match named.space.as_deref() {
        Some(space) if named.item != entry => {
            (Space::resolve(store, space, group).await?, named.item)
        }
        _ => Space::knowledge(store, named.space.as_deref(), &named.item, group).await?,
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
    if !changes.remove_file.is_empty() {
        // That version's files, so a repeat of this command sends the same list.
        let shown = read(&space, &entry, Some(version)).await?;
        body["files"] = json!(kept_files(&shown.body, &changes.remove_file)?);
    }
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

/// The IDs of the entry's files that `removed` doesn't name.
fn kept_files<'a>(entry: &'a Value, removed: &[String]) -> Result<Vec<&'a str>> {
    let files = entry["files"].as_array().ok_or_else(invalid_response)?;
    let mut kept = files
        .iter()
        .map(|file| file["id"].as_str().ok_or_else(invalid_response))
        .collect::<Result<Vec<_>>>()?;
    for token in removed {
        let is_id = Uuid::parse_str(token).is_ok();
        // An ID is never tried as a name, and a token naming two files removes neither.
        let mut named = files.iter().filter(|file| {
            if is_id {
                file["id"] == token.as_str()
            } else {
                file["name"] == token.as_str() || file["key"] == token.as_str()
            }
        });
        let found = match (named.next(), named.next()) {
            (Some(file), None) => &file["id"],
            (None, _) => {
                return Err(Failure::local(
                    CLI_USAGE,
                    format!("This version of the entry has no file '{token}'."),
                ));
            }
            (Some(_), Some(_)) => {
                return Err(Failure::local(
                    CLI_USAGE,
                    format!("'{token}' names more than one file; give the file's ID."),
                ));
            }
        };
        kept.retain(|id| found != id);
    }
    Ok(kept)
}

async fn attach(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    file: &Path,
) -> Result<Outcome> {
    check_upload_path(file)?;
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let write_store = &space.session.store;
    space.session.sign_in.ensure_limits(write_store).await?;
    let inline_limit = space.session.sign_in.limits().inline_upload;
    let prepared = prepare_upload(file, inline_limit)?;
    let mut body = file_start_body(&prepared);
    let http = Http::for_session(&space.session)?;
    let write =
        WriteKey::begin(write_store, &space.session.sign_in, Some(&prepared.digest)).await?;
    let result = async {
        let target = resolve_entry_target(&http, &space, write_store, &write, &entry).await?;
        body["version"] = json!(target.version);
        let start_answer = http
            .authorized_write(
                &space.session,
                (
                    Method::POST,
                    &space.knowledge_path(&target.id.to_string(), Some("attach"))?,
                ),
                &body,
                &write,
            )
            .await?;
        complete_upload(&space, &http, &prepared, file, start_answer).await
    }
    .await;
    finish_entry_write(write_store, &write, result).await
}

async fn create(
    store: &Store,
    supplied: Option<&str>,
    (path, name): (String, Option<String>),
    summary: String,
    source: ContentOptions,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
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
    versioned_request(
        store,
        supplied,
        entry,
        ("restore", json!({"from":version}), None),
    )
    .await
}

async fn versioned_request(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    (operation, mut body, digest): (&str, Value, Option<&str>),
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin(store, &space.session.sign_in, digest).await?;
    let result = async {
        let target = resolve_entry_target(&http, &space, store, &write, &entry).await?;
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
    finish_entry_write(store, &write, result).await
}

async fn resolve_entry_target(
    http: &Http,
    space: &Space,
    store: &Store,
    write: &WriteKey,
    entry: &str,
) -> Result<WriteTarget> {
    if let Some(target) = write.target(store).await? {
        return Ok(target);
    }
    let current = http
        .authorized(
            &space.session,
            Method::GET,
            &space.knowledge_path(entry, None)?,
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
        .await
}

async fn finish_entry_write(
    store: &Store,
    write: &WriteKey,
    result: Result<Value>,
) -> Result<Outcome> {
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result.map(entry_outcome)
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
    let shown = read(&space, &entry, version.or(revision)).await?;
    if let Some(notice) = shown.body["not_kept_notice"].as_str().map(str::to_owned) {
        return Ok(shown.with_notice(&notice));
    }
    Ok(shown)
}

async fn history(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    page: Page,
) -> Result<Outcome> {
    let (space, entry, _) =
        entry_named(store, supplied.as_deref(), &entry, KNOWLEDGE_GROUP).await?;
    list_page(
        &space.session,
        page,
        Listing::builder()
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
                "Change",
            ])
            .fields(vec![
                "version",
                "kind",
                "written_by",
                "approved_by",
                "version_at",
                "request_key",
                "change",
            ])
            .display_field(version_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

async fn list(
    store: &Store,
    supplied: Option<&str>,
    page: Page,
    (folder, keyword): (Option<String>, Option<String>),
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
    let mut command = "knowledge list".to_owned();
    let mut query = Vec::new();
    if let Some(words) = &keyword {
        command.push_str(&format!(" --keyword={}", output::shell_word(words)));
        query.push(("keyword", words.clone()));
    } else if let Some(folder) = folder {
        command.push_str(&format!(" {}", output::shell_word(&folder)));
        query.push(("prefix", folder));
    }
    command.push_str(&format!(" --space {}", space.argument()));
    let mut outcome = list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[KNOWLEDGE_GROUP])?)
            .command(command)
            .query(query)
            .columns(vec!["Path", "Name", "Key", "Summary", "Short link"])
            .fields(vec!["path", "name", "key", "summary", "short_link"])
            .build(),
    )
    .await?;
    if let Some(words) = keyword
        && matches!(mode, OutputMode::Human)
        && outcome.body.as_array().is_some_and(Vec::is_empty)
    {
        let name = spaces::space_name(&space).await;
        outcome.human = Outcome::sentence(
            Value::Null,
            format!("No entries match '{words}' in {name}."),
        )
        .human;
    }
    Ok(outcome)
}

async fn request(
    space: &Space,
    (method, path): (Method, String),
    body: Option<&Value>,
    digest: Option<&str>,
) -> Result<Outcome> {
    let body = Http::for_session(&space.session)?
        .authorized_input(&space.session, (method, &path), body, digest)
        .await?;
    Ok(entry_outcome(body))
}

fn file_label(file: &Value) -> String {
    format!(
        "{} ({})",
        display_value(&file["name"]),
        display_value(&file["id"])
    )
}

fn entry_outcome(body: Value) -> Outcome {
    if body.get("requests").is_some() {
        let attached = body.get("file").map(file_label);
        let outcome = super::person_requests::request_outcome(body);
        return match attached {
            Some(label) => outcome.with_human_footer(format!("File: {label}")),
            None => outcome,
        };
    }
    let removed = body["removed"].is_object();
    let removal_only = body["kind"] == "deletion" && removed;
    let mut values: Vec<_> = [
        ("Path", "path"),
        ("Name", "name"),
        ("Key", "key"),
        ("Short link", "short_link"),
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
    .filter(|(_, field)| {
        !removal_only || !matches!(*field, "rule" | "written_by" | "approved_by" | "at")
    })
    .filter_map(|(label, field)| {
        let value = if field == "state" && body["state"] == "removed" {
            "Removed".to_owned()
        } else {
            version_field(&body, field)
        };
        // A version written directly has no approver, a reversal no writer, and a removed entry no link.
        if value.is_empty() && matches!(field, "written_by" | "approved_by" | "short_link") {
            None
        } else if field == "content" {
            Some(Field::Multiline(label, value))
        } else {
            Some(Field::SingleLine(label, value))
        }
    })
    .collect();
    values.extend(
        body["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|file| Field::SingleLine("File", file_label(file))),
    );
    push_outcome_extras(&body, removed, &mut values);
    let mut outcome = Outcome::new(body.clone(), Fields::builder().values(values).build());
    for field in ["effect", "rule_notice", "moved_notice"] {
        if let Some(line) = body[field].as_str() {
            outcome = outcome.with_human_footer(line.to_owned());
        }
    }
    outcome
}

fn push_outcome_extras(body: &Value, removed: bool, values: &mut Vec<Field>) {
    if let Some(put_back) = body["provenance"]["put_back"].as_object() {
        values.push(Field::SingleLine(
            "Change",
            display_value(&put_back["line"]),
        ));
        values.push(Field::SingleLine(
            "Changed at",
            display_time(&put_back["at"]),
        ));
    }
    if removed {
        values.push(Field::SingleLine(
            "Removed by",
            display_value(&body["removed"]["by"]["name"]),
        ));
        values.push(Field::SingleLine(
            "Removed at",
            display_time(&body["removed"]["at"]),
        ));
    }
}

/// Reads a field of an entry or a History version, whose writer and approver sit in `provenance`.
fn version_field(body: &Value, field: &str) -> String {
    if body["erased"].is_object() {
        return match field {
            "change" => format!(
                "v{} erased{} · {}",
                display_value(&body["version"]),
                body["erased"]["by"]["name"]
                    .as_str()
                    .map_or_else(String::new, |name| format!(" by {name}")),
                display_time(&body["erased"]["at"])
            ),
            "version" => display_field(body, field),
            _ => String::new(),
        };
    }
    let provenance = &body["provenance"];
    match field {
        "written_by" => {
            let writer = &provenance["written_by"];
            match writer["agent"]["name"].as_str() {
                Some(agent) => agent.to_owned(),
                None => display_value(&writer["person"]["name"]),
            }
        }
        "approved_by" => {
            let approver = display_value(&provenance["approved_by"]["name"]);
            let line = match provenance["channel"].as_str() {
                Some(channel) => format!("{approver}, {channel}"),
                None => approver,
            };
            if let Some(editor) = provenance["edited_by"]["name"].as_str() {
                format!("{line} · Edited by {editor} before approving")
            } else {
                line
            }
        }
        "change" => version_change(body),
        "version_at" => {
            let at = provenance["put_back"]["at"]
                .as_str()
                .map_or(&provenance["at"], |_| &provenance["put_back"]["at"]);
            display_time(at)
        }
        "at" => display_time(&provenance["at"]),
        field => display_field(body, field),
    }
}

fn version_change(body: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(line) = body["taken_back"]["line"]
        .as_str()
        .or_else(|| body["provenance"]["put_back"]["line"].as_str())
    {
        parts.push(line.to_owned());
    }
    if let Some(path) = body["previous_path"].as_str() {
        parts.push(format!("Moved from {path}"));
    }
    if let Some(name) = body["previous_name"].as_str() {
        parts.push(format!("Title was {name}"));
    }
    parts.join(" · ")
}

async fn approve_proposal(
    store: &Store,
    (supplied, proposal): (Option<String>, String),
    (hash, no_wait, mode): (String, bool, OutputMode),
    changes: KnowledgeApprovalChanges,
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &proposal, KNOWLEDGE_GROUP).await?;
    let path = space.path(&["knowledge", "proposals", &key, "approve"])?;
    let (mut body, digest) = content::approval_edit(changes)?;
    body["hash"] = json!(hash);
    let response = Http::for_session(&space.session)?
        .decision(&space.session, &path, &body, digest.as_deref())
        .await
        .map_err(super::person_requests::outdated_guidance)?;
    if let Some(receipt) = Outcome::recovered_decision(&response) {
        return Ok(receipt);
    }
    if response[DESTINATION].is_string() {
        let id = Uuid::parse_str(&key).map_err(|_| invalid_response())?;
        let session = &space.session;
        return super::person_requests::hand_off_step_up(session, response, id, (no_wait, mode))
            .await;
    }
    Ok(super::person_requests::request_outcome(response))
}

async fn decline_proposal(
    store: &Store,
    (supplied, proposal): (Option<String>, String),
    hash: String,
    (reason, duplicate_of, text): (Option<DeclineReason>, Option<String>, Option<String>),
) -> Result<Outcome> {
    let (space, key) = Space::item(store, supplied.as_deref(), &proposal, KNOWLEDGE_GROUP).await?;
    let duplicate_of = match duplicate_of {
        Some(value) => Some(
            records::same_space_item(&space, &value, RecordKind::Entry, "--duplicate-of").await?,
        ),
        None => None,
    };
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
    let path = space.path(&["knowledge", "proposals", proposal, action])?;
    let response = Http::for_session(&space.session)?
        .decision(&space.session, &path, &body, None)
        .await?;
    Ok(Outcome::recovered_decision(&response)
        .unwrap_or_else(|| super::person_requests::request_outcome(response)))
}

async fn move_entry(
    store: &Store,
    space: Option<String>,
    entry: String,
    to: String,
) -> Result<Outcome> {
    versioned_request(
        store,
        space.as_deref(),
        &entry,
        ("move", json!({"to":to}), None),
    )
    .await
}

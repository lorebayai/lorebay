use clap::ValueEnum;
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::addressing::{Space, is_knowledge_key};
use crate::args::{OutputMode, Page, PinCommand, PinKind};
use crate::constants::{
    AMBIGUOUS_RECORD, CLI_USAGE, NOT_FOUND_EXIT, PIN_GROUP, PIN_TARGETS, PINS_SURFACE,
};
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::links::{self, Given, Link};
use crate::output::{self, Outcome};
use crate::writes::WriteKey;

use super::records::{self, Target, canonical_key};
use super::{
    Listing, agent_files, api_path, display_value, page_outcome, read_page, spaces, unsupported,
};

pub(super) async fn run(command: PinCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        PinCommand::List { space, kind, page } => list(store, space.as_deref(), kind, page).await,
        PinCommand::Add {
            space,
            record,
            version,
        } => {
            let pin = if let Some((kind, raw_query)) = record_short_link(&record) {
                let space = Space::of_record(store, space.as_deref(), &record, PIN_GROUP).await?;
                require_pins(&space)?;
                let query = Url::parse(&format!("http://localhost/?{raw_query}"))
                    .map(|url| url.query_pairs().into_owned().collect::<Vec<_>>())
                    .map_err(|_| wrong_kind())?;
                check_short_query(kind, &query, version)?;
                PinInput {
                    space,
                    record: Record::Reference(record),
                    version,
                }
            } else {
                resolve(store, space.as_deref(), &record, version).await?
            };
            add(&pin, mode).await
        }
        PinCommand::Move { space, record, to } => {
            let pin = resolve(store, space.as_deref(), &record, None).await?;
            edit(&pin, Edit::Move(to), mode).await
        }
        PinCommand::Remove { space, record } => {
            let pin = resolve(store, space.as_deref(), &record, None).await?;
            edit(&pin, Edit::Remove, mode).await
        }
    }
}

const FILES: &str = "files";
const GOALS: &str = "goals";
const KNOWLEDGE: &str = "knowledge";
const KNOWLEDGE_ENTRY_REMOVED: &str = "knowledge.entry_removed";
const LIVE: &str = "live";
const REQUESTS: &str = "requests";
const TASKS: &str = "tasks";

#[derive(Clone, Debug)]
enum Record {
    Address(Target),
    Goal(String),
    LiveView(String),
    Reference(String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PinInput {
    space: Space,
    record: Record,
    version: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Move(i64),
    Remove,
}

#[derive(Clone, Debug)]
enum EditTarget<'a> {
    Entry(&'a str),
    File { task: &'a str, name: &'a str },
    FileId(&'a str),
    Key(&'a str),
    Path(&'a str),
}

async fn list(
    store: &Store,
    input: Option<&str>,
    kind: Option<PinKind>,
    page: Page,
) -> Result<Outcome> {
    let space = Space::required(store, input, PIN_GROUP).await?;
    require_pins(&space)?;
    let mut command = format!("pin list --space {}", space.argument());
    let mut query = Vec::new();
    if let Some(kind) = kind.and_then(|kind| kind.to_possible_value()) {
        let kind = kind.get_name();
        command.push_str(&format!(" --kind {}", output::shell_word(kind)));
        query.push(("kind", kind.to_owned()));
    }
    let listing = Listing::builder()
        .path(space.path(&[PINS_SURFACE])?)
        .command(command)
        .columns(vec!["Place", "Kind", "Target", "Name", "Version"])
        .fields(vec!["place", "kind", "target", "name", "version"])
        .display_field(pin_field as fn(&Value, &str) -> String)
        .query(query)
        .build();
    let body = read_page(&space.session, &page, &listing).await?;
    let count = body["count"].as_u64().ok_or_else(invalid_response)?;
    let mut outcome = page_outcome(&listing, &body)?;
    if let Value::Array(items) = &mut outcome.body {
        items.push(json!({"count": count}));
    }
    Ok(outcome.with_human_footer(format!("Pins: {count}")))
}

async fn add(input: &PinInput, mode: OutputMode) -> Result<Outcome> {
    let space = &input.space;
    let target = match &input.record {
        Record::Goal(path) | Record::Reference(path) => path.clone(),
        Record::LiveView(key) => address_path(space, TASKS, &format!("{key}/{LIVE}"))?,
        Record::Address(Target::File(key)) => address_path(space, FILES, key)?,
        Record::Address(Target::Task(key)) => address_path(space, TASKS, key)?,
        Record::Address(Target::Request(key)) => address_path(space, REQUESTS, key)?,
        Record::Address(Target::Knowledge(path)) => address_path(space, KNOWLEDGE, path)?,
        Record::Address(Target::TaskFile { task, name }) => {
            address_path(space, FILES, &format!("{task}/{name}"))?
        }
        Record::Address(
            Target::Space
            | Target::SpaceSection
            | Target::Goal(_)
            | Target::GoalHistory
            | Target::CheckFile,
        ) => return Err(wrong_kind()),
    };
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[PINS_SURFACE])?,
            Some(&json!({"target": target, "version": input.version})),
        )
        .await?;
    if matches!(mode, OutputMode::Json) {
        return Ok(Outcome::sentence(body, ""));
    }
    let pin = &body["pin"];
    let mut label = target_label(&pin["target"]).to_owned();
    if let Some(version) = pin["version"]["number"].as_i64() {
        label.push_str(&format!(" v{version}"));
    }
    let place = display_value(&pin["place"]);
    let name = spaces::space_name(space).await;
    Ok(Outcome::sentence(
        body,
        format!("Pinned {label} in {name}, place {place}."),
    ))
}

async fn edit(input: &PinInput, edit: Edit, mode: OutputMode) -> Result<Outcome> {
    let space = &input.space;
    let target = edit_target(&input.record)?;
    let body = match target {
        EditTarget::Key(key) => send_edit(space, edit, key, None).await?,
        _ => edit_by_path(space, edit, &target).await?,
    };
    if matches!(mode, OutputMode::Json) {
        return Ok(Outcome::sentence(body, ""));
    }
    let name = spaces::space_name(space).await;
    let line = match edit {
        Edit::Move(_) => {
            let label = target_label(&body["pin"]["target"]);
            let place = display_value(&body["pin"]["place"]);
            format!("Moved {label} to place {place} in {name}.")
        }
        Edit::Remove => {
            let label = removed_label(space, target).await;
            format!("Unpinned {label} in {name}.")
        }
    };
    Ok(Outcome::sentence(body, line))
}

async fn send_edit(space: &Space, edit: Edit, id: &str, write: Option<&WriteKey>) -> Result<Value> {
    let (method, path, body) = match edit {
        Edit::Move(place) => (
            Method::POST,
            space.path(&[PINS_SURFACE, id, "move"])?,
            Some(json!({"place": place})),
        ),
        Edit::Remove => (Method::DELETE, space.path(&[PINS_SURFACE, id])?, None),
    };
    let http = Http::for_session(&space.session)?;
    match write {
        Some(write) => {
            http.authorized_keyed(&space.session, (method, &path), body.as_ref(), write)
                .await
        }
        None => {
            http.authorized(&space.session, method, &path, body.as_ref())
                .await
        }
    }
}

async fn edit_by_path(space: &Space, edit: Edit, target: &EditTarget<'_>) -> Result<Value> {
    let session = &space.session;
    let store = &session.store;
    let write = WriteKey::begin_with_target(store, &session.sign_in).await?;
    let result = async {
        let bound = match write.target(store).await? {
            Some(bound) => bound,
            None => match find_edit_id(space, target).await {
                Ok(id) => {
                    write
                        .bind_target(store, WriteTarget::builder().id(id).version(None).build())
                        .await?
                }
                Err(error) => write.target(store).await?.ok_or(error)?,
            },
        };
        send_edit(space, edit, &bound.id.to_string(), Some(&write)).await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

async fn resolve(
    store: &Store,
    supplied: Option<&str>,
    input: &str,
    version: Option<i64>,
) -> Result<PinInput> {
    let given = if !input.contains("://")
        && (supplied.is_some() || !input.contains('/') || records::is_qualified_reference(input))
    {
        Given::Reference(input)
    } else {
        links::given(input)?
    };
    let Given::Link { raw, url } = given else {
        let (space, item) = reference(store, supplied, input).await?;
        require_pins(&space)?;
        let record = match canonical_key(&item, 'G') {
            Some(key) => Record::Goal(address_path(&space, GOALS, &key)?),
            None => Record::Reference(item),
        };
        return Ok(PinInput {
            space,
            record,
            version,
        });
    };
    if supplied.is_some() {
        return Err(Failure::local(CLI_USAGE, records::LINK_WITH_SPACE));
    }
    let (api, link) = links::on_server(store, raw, &url, None)?;
    let (store, address, version) = match link {
        Link::Address(address) => (store.clone(), address, version),
        Link::Short(short) => {
            let version = check_short_query(&short.kind, &short.query, version)?;
            let (store, link) = records::read_short_pin(store, &short, &api).await?;
            if matches!(short.kind.as_str(), "f" | "k") {
                return short_item_pin(&store, &short, &link, &api, version).await;
            }
            let address = records::canonical_address(&store, &link, &api)?;
            (store, address, version)
        }
    };
    let version = records::merge_version(records::version_query(&address.query)?, version)?;
    let parts: Vec<_> = address.segments.iter().map(String::as_str).collect();
    let (namespace, slug, rest) = records::address_parts(&parts)?;
    let space = records::link_space(&store, namespace, slug, &api, PIN_GROUP).await?;
    require_pins(&space)?;
    let record = address_record(&parts, rest, &address.query)?;
    Ok(PinInput {
        space,
        record,
        version,
    })
}

async fn short_item_pin(
    store: &Store,
    short: &links::ShortLink,
    link: &Value,
    api: &str,
    version: Option<i64>,
) -> Result<PinInput> {
    let namespace = link["namespace"]["slug"]
        .as_str()
        .ok_or_else(Failure::not_found)?;
    let slug = link["space"]["slug"]
        .as_str()
        .ok_or_else(Failure::not_found)?;
    let space_id = link["space"]["id"]
        .as_str()
        .ok_or_else(Failure::not_found)?;
    Uuid::parse_str(space_id).map_err(|_| Failure::not_found())?;
    let item = link["id"].as_str().ok_or_else(Failure::not_found)?;
    Uuid::parse_str(item).map_err(|_| Failure::not_found())?;
    let mut space = records::link_space(store, namespace, slug, api, PIN_GROUP).await?;
    space.id = Some(space_id.to_owned());
    require_pins(&space)?;
    let target = if short.kind == "f" {
        Target::File(item.to_owned())
    } else {
        Target::Knowledge(item.to_owned())
    };
    Ok(PinInput {
        space,
        record: Record::Address(target),
        version,
    })
}

fn check_short_query(
    kind: &str,
    query: &[(String, String)],
    version: Option<i64>,
) -> Result<Option<i64>> {
    let version = records::merge_version(records::version_query(query)?, version)?;
    if version.is_some() && kind != "f" {
        return Err(wrong_kind());
    }
    Ok(version)
}

fn record_short_link(input: &str) -> Option<(&str, &str)> {
    let path = input.split_once('#').map_or(input, |(path, _)| path);
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let kind = path
        .strip_prefix("/f/")
        .map(|token| ("f", token))
        .or_else(|| path.strip_prefix("/k/").map(|token| ("k", token)))?;
    (!kind.1.is_empty() && !kind.1.contains('/')).then_some((kind.0, query))
}

fn address_record(parts: &[&str], rest: &[&str], query: &[(String, String)]) -> Result<Record> {
    if let Some(key) = records::request_key(query)? {
        return Ok(Record::Address(Target::Request(key)));
    }
    if let [TASKS, key, LIVE] = rest {
        let task = records::canonical_key(key, 'T')
            .or_else(|| records::is_task_id(key).then(|| (*key).to_owned()))
            .ok_or_else(Failure::not_found)?;
        return Ok(Record::LiveView(task));
    }
    Ok(match records::target(rest)? {
        Target::Goal(_) | Target::GoalHistory | Target::CheckFile => Record::Goal(web_path(parts)?),
        other => Record::Address(other),
    })
}

async fn reference(store: &Store, supplied: Option<&str>, input: &str) -> Result<(Space, String)> {
    let key = |value: &str| {
        ['F', 'K', 'T', 'R', 'G']
            .into_iter()
            .find_map(|letter| canonical_key(value, letter))
            .or_else(|| records::is_task_id(value).then(|| value.to_owned()))
            .or_else(|| Uuid::parse_str(value).ok().map(|id| id.to_string()))
    };
    if input.split_once('#').is_some_and(|(prefix, item)| {
        key(item).is_some() && (prefix.is_empty() || records::is_qualified_reference(input))
    }) {
        let (space, item) = Space::item(store, supplied, input, PIN_GROUP).await?;
        return Ok((space, key(&item).unwrap_or(item)));
    }
    let canonical = key(input).unwrap_or_else(|| input.to_owned());
    api_path(&input.split('/').collect::<Vec<_>>())?;
    let space = Space::of_record(store, supplied, &canonical, PIN_GROUP).await?;
    Ok((space, canonical))
}

fn edit_target(record: &Record) -> Result<EditTarget<'_>> {
    match record {
        Record::Address(Target::File(id)) if Uuid::parse_str(id).is_ok() => {
            Ok(EditTarget::FileId(id))
        }
        Record::Address(Target::File(key)) => Ok(EditTarget::Key(key)),
        Record::Address(Target::Knowledge(key)) if canonical_key(key, 'K').is_some() => {
            Ok(EditTarget::Key(key))
        }
        Record::Address(Target::Knowledge(path)) if !path.starts_with("proposals/") => {
            Ok(EditTarget::Entry(path))
        }
        Record::LiveView(key) => Ok(EditTarget::Key(key)),
        Record::Address(Target::TaskFile { task, name }) => Ok(EditTarget::File { task, name }),
        Record::Reference(key)
            if is_knowledge_key(key)
                || canonical_key(key, 'F').is_some()
                || canonical_key(key, 'T').is_some()
                || records::is_task_id(key) =>
        {
            Ok(EditTarget::Key(key))
        }
        Record::Reference(path)
            if !['T', 'R']
                .into_iter()
                .any(|letter| canonical_key(path, letter).is_some()) =>
        {
            Ok(EditTarget::Path(path))
        }
        _ => Err(wrong_kind()),
    }
}

async fn find_edit_id(space: &Space, target: &EditTarget<'_>) -> Result<Uuid> {
    let id = match *target {
        EditTarget::Entry(path) => entry_id(space, path).await?,
        EditTarget::File { task, name } => {
            agent_files::exact_file_id_on_task(space, task, name).await?
        }
        EditTarget::FileId(id) => {
            let file = Http::for_session(&space.session)?
                .authorized(
                    &space.session,
                    Method::GET,
                    &space.path(&[FILES, id])?,
                    None,
                )
                .await?;
            file["id"].as_str().ok_or_else(invalid_response)?.to_owned()
        }
        EditTarget::Path(path) => {
            let task_file = path
                .split_once('/')
                .and_then(|(task, name)| canonical_key(task, 'T').map(|key| (key, name)));
            let file = match task_file {
                Some((task, name)) => {
                    optional_match(agent_files::exact_file_id_on_task(space, &task, name).await)?
                }
                None => None,
            };
            let entry = match entry_id(space, path).await {
                Err(Failure::Local {
                    code: KNOWLEDGE_ENTRY_REMOVED,
                    ..
                }) if file.is_some() => None,
                other => optional_match(other)?,
            };
            match (file, entry) {
                (Some(_), Some(_)) => return Err(Failure::local(CLI_USAGE, AMBIGUOUS_RECORD)),
                (Some(id), None) | (None, Some(id)) => id,
                (None, None) => return Err(Failure::not_found()),
            }
        }
        EditTarget::Key(key) => key.to_owned(),
    };
    Uuid::parse_str(&id).map_err(|_| invalid_response())
}

async fn entry_id(space: &Space, path: &str) -> Result<String> {
    let result = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.knowledge_path(path, None)?,
            None,
        )
        .await;
    let entry = match result {
        Err(Failure::Server { body, .. }) if body["status"] == 405 => {
            return Err(Failure::not_found());
        }
        other => other?,
    };
    if entry["kind"] == "deletion" {
        return Err(Failure::local(
            KNOWLEDGE_ENTRY_REMOVED,
            "Entry was removed.",
        ));
    }
    if entry["items"].is_array()
        || entry.get("moved_notice").is_some()
        || (entry["state"] == "proposed" && entry["version"].is_null())
    {
        return Err(Failure::not_found());
    }
    entry["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(invalid_response)
}

fn optional_match(result: Result<String>) -> Result<Option<String>> {
    match result {
        Err(error) if error.exit_code() == NOT_FOUND_EXIT => Ok(None),
        other => other.map(Some),
    }
}

async fn removed_label(space: &Space, target: EditTarget<'_>) -> String {
    let key = match target {
        EditTarget::Entry(path) if Uuid::parse_str(path).is_ok() => path,
        EditTarget::Entry(path) | EditTarget::Path(path) => return path.to_owned(),
        EditTarget::File { task, name } => return format!("{task}/{name}"),
        EditTarget::FileId(key) | EditTarget::Key(key) => key,
    };
    if key.starts_with("T-") {
        return key.to_owned();
    }
    if records::is_task_id(key) {
        if let Some(task) = spaces::best_effort_get(space, space.path(&[TASKS, key])).await
            && let Some(task_key) = task["key"].as_str()
        {
            return task_key.to_owned();
        }
        return key.to_owned();
    }
    if !matches!(target, EditTarget::Entry(_))
        && !key.starts_with("K-")
        && let Some(file) = spaces::best_effort_get(space, space.path(&[FILES, key])).await
    {
        let label = if file["kind"] == "link" {
            &file["key"]
        } else {
            &file["name"]
        };
        return label.as_str().unwrap_or(key).to_owned();
    }
    if !matches!(target, EditTarget::FileId(_))
        && !key.starts_with("F-")
        && let Some(entry) = spaces::best_effort_get(space, space.knowledge_path(key, None)).await
        && let Some(path) = entry["path"].as_str()
    {
        return path.to_owned();
    }
    key.to_owned()
}

fn require_pins(space: &Space) -> Result<()> {
    if space.session.sign_in.lists(PINS_SURFACE) {
        Ok(())
    } else {
        Err(unsupported(&[PIN_GROUP.to_owned()]))
    }
}

fn address_path(space: &Space, section: &str, item: &str) -> Result<String> {
    let mut parts = vec![
        space.session.sign_in.namespace.as_str(),
        space.reference(),
        section,
    ];
    parts.extend(item.split('/'));
    web_path(&parts)
}

fn web_path(parts: &[&str]) -> Result<String> {
    Ok(api_path(parts)?.replacen("/v1/", "/", 1))
}

fn wrong_kind() -> Failure {
    Failure::local(CLI_USAGE, PIN_TARGETS)
}

fn target_label(target: &Value) -> &str {
    target["path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .or_else(|| target["key"].as_str())
        .unwrap_or_default()
}

fn pin_field(pin: &Value, field: &str) -> String {
    match field {
        "target" => target_label(&pin["target"]).to_owned(),
        "kind" | "name" => display_value(&pin["target"][field]),
        "version" => match (pin["version"]["number"].as_i64(), pin["newer"].as_i64()) {
            (Some(version), Some(newer)) => format!("v{version} · v{newer} is newer"),
            (Some(version), None) => format!("v{version}"),
            (None, _) => String::new(),
        },
        _ => display_value(&pin[field]),
    }
}

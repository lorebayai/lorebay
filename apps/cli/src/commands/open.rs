use lorebay_types::is_reserved;
use reqwest::Method;
use serde_json::json;
use uuid::Uuid;

use crate::addressing::{Space, invalid_reference, resolve_sign_in};
use crate::constants::{
    CLI_BROWSER_STEP, CLI_USAGE, CODE, NAMESPACES, NOT_FOUND_EXIT, OPEN_COMMAND,
};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::links::{self, Address, Given, Link, ShortLink};
use crate::output::Outcome;

use super::{agent_files, api_path, knowledge, person_requests, spaces, tasks, unsupported};

pub(super) async fn run(store: &Store, link: &str, supplied: Option<&str>) -> Result<Outcome> {
    match links::given(link)? {
        Given::Reference(reference) => open_reference(store, supplied, reference).await,
        Given::Link { raw, url } => {
            if supplied.is_some() {
                return Err(Failure::local(
                    CLI_USAGE,
                    "--space names the space of a #key reference; an address or a short link names its own.",
                ));
            }
            let (api, link) = links::on_server(store, raw, &url, None)?;
            match link {
                Link::Address(address) => open_address(store, &address, &api).await,
                Link::Short(short) => open_short(store, raw, &short, &api).await,
            }
        }
    }
}

#[derive(Clone, Debug)]
enum Target {
    File(String),
    Knowledge(String),
    Request(String),
    Space,
    Task(String),
    TaskFile { task: String, name: String },
}

const COMPARE: &str = "compare";
const DECISION: &str = "decision";
const FILES: &str = "files";
const FILE_VERSIONS: &str = "file versions";
const GOAL: &str = "goal";
const GOALS: &str = "goals";
const KNOWLEDGE: &str = "knowledge";
const LATEST_VERSION: &str = "latest_version";
const LINKS: &str = "links";
const LIVE: &str = "live";
const METHOD_NOT_ALLOWED: &str = "validation.method_not_allowed";
const REFERENCE_LETTERS: &str = "DFGKRST";
const REQUEST_QUERY: &str = "request";
const REQUESTS: &str = "requests";
const REVISION_QUERY: &str = "r";
const SETTINGS: &str = "settings";
const SPACE_SECTIONS: [&str; 7] = [
    "feed",
    "files",
    "goals",
    "knowledge",
    "members",
    "settings",
    "tasks",
];
const SUGGESTION: &str = "suggestion";
const TASK_ID_ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
const TASK_ID_CHARS: usize = 26;
const TASKS: &str = "tasks";
const VERSION_QUERY: &str = "v";

async fn open_reference(store: &Store, supplied: Option<&str>, reference: &str) -> Result<Outcome> {
    let key = reference.rsplit_once('#').map_or(reference, |(_, key)| key);
    let letter = key_letter(key).ok_or_else(invalid_reference)?;
    match letter {
        'D' => return Err(unsupported(&[DECISION.to_owned()])),
        'G' => return Err(unsupported(&[GOAL.to_owned()])),
        'S' => return Err(unsupported(&[SUGGESTION.to_owned()])),
        _ => {}
    }
    let (space, key) = Space::item(store, supplied, reference, OPEN_COMMAND)?;
    match letter {
        'F' => agent_files::read(&space, &key).await,
        'K' => knowledge::read(&space, &key, None).await,
        'R' => request_and_target(&space, &key).await,
        'T' => tasks::read(&space, &key).await,
        _ => Err(invalid_reference()),
    }
}

async fn open_address(store: &Store, address: &Address, api: &str) -> Result<Outcome> {
    refuse_versions(&address.query)?;
    let revision = revision(&address.query)?;
    let request = request_key(&address.query)?;
    let parts: Vec<&str> = address.segments.iter().map(String::as_str).collect();
    let [namespace, slug, rest @ ..] = parts.as_slice() else {
        return Err(Failure::not_found());
    };
    if is_reserved(namespace) || *slug == SETTINGS {
        return Err(Failure::not_found());
    }
    let target = target(rest)?;
    let space = Space::named(store, namespace, slug, OPEN_COMMAND)?;
    if space.session.sign_in.bases.api != api {
        return Err(Failure::login_required());
    }
    let object = match target {
        Target::File(file) => agent_files::read(&space, &file).await?,
        Target::Knowledge(path) => knowledge_entry(&space, &path, revision).await?,
        Target::Request(key) => return request_and_target(&space, &key).await,
        Target::Space => spaces::read(&space).await?,
        Target::Task(task) => tasks::read(&space, &task).await?,
        Target::TaskFile { task, name } => agent_files::read_on_task(&space, &task, &name).await?,
    };
    match request {
        Some(key) => Ok(person_requests::show(&space, &key)
            .await?
            .followed_by(object)),
        None => Ok(object),
    }
}

async fn open_short(store: &Store, raw: &str, short: &ShortLink, api: &str) -> Result<Outcome> {
    let kind = match short.kind.as_str() {
        "c" | "u" => {
            return Err(Failure::local(
                CLI_BROWSER_STEP,
                format!("Open this link in a browser to continue: {raw}"),
            ));
        }
        "g" => return Err(unsupported(&[GOAL.to_owned()])),
        "n" => return Err(unsupported(&[SUGGESTION.to_owned()])),
        "f" => "file",
        "k" => "knowledge",
        "r" => "request",
        "s" => "space",
        "t" => "task",
        _ => return Err(Failure::not_found()),
    };
    refuse_versions(&short.query)?;
    let revision = revision(&short.query)?;
    let session = resolve_sign_in(store, OPEN_COMMAND)?;
    if session.sign_in.bases.api != api {
        return Err(Failure::login_required());
    }
    let mut path = api_path(&[NAMESPACES, &session.sign_in.namespace, LINKS, &short.token])?;
    if let Some(revision) = revision {
        path.push_str(&format!("?{REVISION_QUERY}={revision}"));
    }
    let link = Http::new()?
        .authorized(&session, Method::GET, &path, None)
        .await?;
    if link["kind"] != kind {
        return Err(Failure::not_found());
    }
    if link["space"].is_null() {
        return Err(unsupported(&[kind.to_owned()]));
    }
    let address = link["address"].as_str().ok_or_else(Failure::not_found)?;
    let Given::Link {
        raw: canonical,
        url,
    } = links::given(address).map_err(|_| Failure::not_found())?
    else {
        return Err(Failure::not_found());
    };
    let (_, Link::Address(address)) = links::on_server(store, canonical, &url, Some(api))? else {
        return Err(Failure::not_found());
    };
    let outcome = open_address(store, &address, api).await?;
    Ok(match link["notice"].as_str() {
        Some(notice) => outcome.with_notice(notice),
        None => outcome,
    })
}

async fn knowledge_entry(space: &Space, path: &str, revision: Option<i64>) -> Result<Outcome> {
    let entry = entry_only(knowledge::read(space, path, revision).await)?;
    let Some(revision) = revision else {
        return Ok(entry);
    };
    let current = entry_only(knowledge::read(space, path, None).await)?;
    match current.body["version"].as_i64() {
        Some(latest) if latest > revision => {
            let mut entry =
                entry.with_notice(&format!("A later version exists: version {latest}."));
            entry.body[LATEST_VERSION] = json!(latest);
            Ok(entry)
        }
        _ => Ok(entry),
    }
}

async fn request_and_target(space: &Space, key: &str) -> Result<Outcome> {
    let request = person_requests::show(space, key).await?;
    let target = &request.body["target"];
    let Some(id) = target["id"]
        .as_str()
        .filter(|_| target["kind"] == "entry")
        .map(str::to_owned)
    else {
        return Ok(request);
    };
    match knowledge::read(space, &id, None).await {
        Ok(entry) => Ok(request.followed_by(entry)),
        Err(failure) if failure.exit_code() == NOT_FOUND_EXIT => Ok(request),
        Err(failure) => Err(failure),
    }
}

fn canonical_key(text: &str, letter: char) -> Option<String> {
    let (prefix, number) = text.split_once('-')?;
    let matches = prefix.len() == 1 && prefix.eq_ignore_ascii_case(&letter.to_string());
    positive(number)
        .filter(|_| matches)
        .map(|number| format!("{letter}-{number}"))
}

/// Keeps an entry read; a history page or an operation path (`…/move`, `…/restore`) is the generic answer.
fn entry_only(result: Result<Outcome>) -> Result<Outcome> {
    match result {
        Ok(outcome) if outcome.body["id"].is_string() => Ok(outcome),
        Ok(_) => Err(Failure::not_found()),
        Err(failure) if failure.body()[CODE] == METHOD_NOT_ALLOWED => Err(Failure::not_found()),
        Err(failure) => Err(failure),
    }
}

fn key_letter(key: &str) -> Option<char> {
    let (letter, number) = key.split_once('-')?;
    let [letter] = letter.as_bytes() else {
        return None;
    };
    let letter = char::from(*letter);
    (REFERENCE_LETTERS.contains(letter) && positive(number).is_some()).then_some(letter)
}

fn key_or_uuid(text: &str, letter: char) -> Result<String> {
    canonical_key(text, letter)
        .or_else(|| Uuid::parse_str(text).ok().map(|_| text.to_owned()))
        .ok_or_else(Failure::not_found)
}

fn positive(text: &str) -> Option<i64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits || text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

fn query_value<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn refuse_versions(query: &[(String, String)]) -> Result<()> {
    if query_value(query, VERSION_QUERY).is_some() {
        return Err(unsupported(&[FILE_VERSIONS.to_owned()]));
    }
    if query_value(query, COMPARE).is_some() {
        return Err(unsupported(&[COMPARE.to_owned()]));
    }
    Ok(())
}

fn request_key(query: &[(String, String)]) -> Result<Option<String>> {
    query_value(query, REQUEST_QUERY)
        .map(|text| key_or_uuid(text, 'R'))
        .transpose()
}

fn revision(query: &[(String, String)]) -> Result<Option<i64>> {
    query_value(query, REVISION_QUERY)
        .map(|text| positive(text).ok_or_else(Failure::not_found))
        .transpose()
}

fn target(rest: &[&str]) -> Result<Target> {
    Ok(match rest {
        [] => Target::Space,
        [section] if SPACE_SECTIONS.contains(section) => Target::Space,
        [GOALS, ..] => return Err(unsupported(&[GOAL.to_owned()])),
        [TASKS, key] | [TASKS, key, LIVE] => Target::Task(task_key_or_id(key)?),
        [KNOWLEDGE, segment] => {
            Target::Knowledge(canonical_key(segment, 'K').unwrap_or_else(|| (*segment).to_owned()))
        }
        [KNOWLEDGE, path @ ..] => Target::Knowledge(path.join("/")),
        [FILES, file] => Target::File(key_or_uuid(file, 'F')?),
        [FILES, task, name @ ..] => Target::TaskFile {
            task: canonical_key(task, 'T').ok_or_else(Failure::not_found)?,
            name: name.join("/"),
        },
        [REQUESTS, key] => Target::Request(key_or_uuid(key, 'R')?),
        _ => return Err(Failure::not_found()),
    })
}

fn task_key_or_id(text: &str) -> Result<String> {
    if let Some(key) = canonical_key(text, 'T') {
        return Ok(key);
    }
    let valid_id = text.len() == TASK_ID_CHARS
        && matches!(text.as_bytes().first(), Some(b'0'..=b'7'))
        && text.bytes().all(|byte| TASK_ID_ALPHABET.contains(&byte));
    valid_id
        .then(|| text.to_owned())
        .ok_or_else(Failure::not_found)
}

use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::{Space, invalid_reference};
use crate::constants::{CLI_BROWSER_STEP, CLI_USAGE, CODE, NOT_FOUND_EXIT, OPEN_COMMAND};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::links::{self, Address, Given, Link, ShortLink};
use crate::output::Outcome;

use super::records::{
    CHECK_FILES, GOAL_HISTORY, LINK_WITH_SPACE, TASK_ID_ALPHABET, Target, address_parts,
    canonical_address, compare_query, knowledge_versions, link_space, positive, read_short,
    refuse_versions, request_key, revision, target, version_query,
};
use super::{agent_files, goals, knowledge, person_requests, spaces, tasks, unsupported};

type VersionSelection = (Option<i64>, Option<(i64, i64)>);

pub(super) async fn run(store: &Store, link: &str, supplied: Option<&str>) -> Result<Outcome> {
    let (raw, url) = match links::given(link) {
        Ok(Given::Reference(reference)) => {
            return open_reference(store, supplied, reference).await;
        }
        Ok(Given::Link { raw, url }) => (raw, url),
        Err(original) => return open_short_fragment(store, link, supplied, original).await,
    };
    if supplied.is_some() {
        return Err(Failure::local(CLI_USAGE, LINK_WITH_SPACE));
    }
    let (api, parsed) = links::on_server(store, raw, &url, None)?;
    match parsed {
        Link::Address(address) => open_address(store, &address, &api).await,
        Link::Short(short) => {
            let (raw, short) = clean_short_link(store, raw, short, &api);
            open_short(store, raw, &short, &api).await
        }
    }
}

async fn open_short_fragment(
    store: &Store,
    input: &str,
    supplied: Option<&str>,
    original: Failure,
) -> Result<Outcome> {
    let Some(cleaned) = strip_short_link_paste(input) else {
        return Err(original);
    };
    let Ok(Given::Link { raw, url }) = links::given(cleaned) else {
        return Err(original);
    };
    let Ok((api, Link::Short(short))) = links::on_server(store, raw, &url, None) else {
        return Err(original);
    };
    if supplied.is_some() {
        return Err(Failure::local(CLI_USAGE, LINK_WITH_SPACE));
    }
    open_short(store, raw, &short, &api).await
}

// Stored short link tokens are eight lowercase Crockford Base32 characters.
const SHORT_LINK_CHARS: usize = 8;

fn strip_short_link_paste(input: &str) -> Option<&str> {
    let trimmed = input.trim_end_matches(['.', ',', ')']);
    let cleaned = trimmed
        .split_once('#')
        .map_or(trimmed, |(before, _)| before);
    (!cleaned.is_empty() && cleaned != input).then_some(cleaned)
}

fn clean_short_link<'a>(
    store: &Store,
    raw: &'a str,
    short: ShortLink,
    expected_api: &str,
) -> (&'a str, ShortLink) {
    if !raw.ends_with(['.', ',', ')']) {
        return (raw, short);
    }
    let Some(cleaned) = strip_short_link_paste(raw) else {
        return (raw, short);
    };
    if let Ok(Given::Link { raw: next, url }) = links::given(cleaned)
        && let Ok((_, Link::Short(parsed))) =
            links::on_server(store, next, &url, Some(expected_api))
    {
        return (next, parsed);
    }
    (raw, short)
}

fn is_short_link_token(token: &str) -> bool {
    token.len() == SHORT_LINK_CHARS && token.bytes().all(|byte| TASK_ID_ALPHABET.contains(&byte))
}

const DECISION: &str = "decision";
const LATEST_VERSION: &str = "latest_version";
const METHOD_NOT_ALLOWED: &str = "validation.method_not_allowed";
const REFERENCE_LETTERS: &str = "DFGKRST";
const SUGGESTION: &str = "suggestion";

async fn open_reference(store: &Store, supplied: Option<&str>, reference: &str) -> Result<Outcome> {
    let key = reference.rsplit_once('#').map_or(reference, |(_, key)| key);
    let letter = key_letter(key).ok_or_else(invalid_reference)?;
    if letter == 'D' {
        return Err(unsupported(&[DECISION.to_owned()]));
    }
    let (space, key) = Space::item(store, supplied, reference, OPEN_COMMAND).await?;
    match letter {
        'G' => goal_record(&space, &key, None).await,
        'F' => agent_files::read(&space, &key, None).await,
        'K' => knowledge::read(&space, &key, None).await,
        'R' => request_and_target(&space, &key).await,
        'S' => suggestion_and_target(&space, &key).await,
        'T' => tasks::read(&space, &key).await,
        _ => Err(invalid_reference()),
    }
}

async fn open_address(store: &Store, address: &Address, api: &str) -> Result<Outcome> {
    let parts: Vec<&str> = address.segments.iter().map(String::as_str).collect();
    let (namespace, slug, rest) = address_parts(&parts)?;
    let target = target(rest)?;
    let version = address_versions(&target, address);
    let space = link_space(store, namespace, slug, api, OPEN_COMMAND).await?;
    let has_request = address.query.iter().any(|(key, _)| key == "request");
    let member = if has_request
        || matches!(
            target,
            Target::SpaceSection | Target::GoalHistory | Target::CheckFile
        )
        || (!rest.is_empty() && version.is_err())
    {
        Some(spaces::read(&space, true).await?)
    } else {
        None
    };
    let (version, comparison) = version?;
    let revision = revision(&address.query)?;
    let request = request_key(&address.query)?;
    let object = match target {
        Target::File(file) => file_record(&space, &file, (version, comparison)).await?,
        Target::Goal(goal) => goal_record(&space, &goal, version).await?,
        Target::GoalHistory => return Err(unsupported(&[GOAL_HISTORY.to_owned()])),
        Target::CheckFile => return Err(unsupported(&[CHECK_FILES.to_owned()])),
        Target::Knowledge(path) => knowledge_entry(&space, &path, revision).await?,
        Target::Request(key) => return request_and_target(&space, &key).await,
        Target::Space | Target::SpaceSection => match member {
            Some(member) => member,
            None => spaces::read(&space, false).await?,
        },
        Target::Task(task) => tasks::read(&space, &task).await?,
        Target::TaskFile { task, name } => {
            task_file_record(&space, &task, &name, (version, comparison)).await?
        }
    };
    match request {
        Some(key) => Ok(person_requests::show(&space, &key)
            .await?
            .followed_by(object)),
        None => Ok(object),
    }
}

fn address_versions(target: &Target, address: &Address) -> Result<VersionSelection> {
    match target {
        Target::File(_) | Target::TaskFile { .. } => match compare_query(&address.query)? {
            Some(range) => Ok((None, Some(range))),
            None => version_query(&address.query).map(|version| (version, None)),
        },
        Target::Goal(_) => {
            if address.query.iter().any(|(key, _)| key == "compare") {
                return Err(Failure::not_found());
            }
            version_query(&address.query).map(|version| (version, None))
        }
        Target::Knowledge(_) => knowledge_versions(&address.query).map(|()| (None, None)),
        _ => refuse_versions(&address.query).map(|()| (None, None)),
    }
}

async fn open_short(store: &Store, raw: &str, short: &ShortLink, api: &str) -> Result<Outcome> {
    let mut short = short.clone();
    short.token = short.token.to_ascii_lowercase();
    if !is_short_link_token(&short.token) {
        return Err(Failure::local(
            CLI_USAGE,
            format!("This short link looks mistyped: {raw}."),
        ));
    }
    let short = &short;
    let kind = match short.kind.as_str() {
        "c" | "u" => {
            return Err(Failure::local(
                CLI_BROWSER_STEP,
                format!("Open this link in a browser to continue: {raw}"),
            ));
        }
        "g" => "goal",
        "n" => SUGGESTION,
        "f" => "file",
        "k" => "knowledge",
        "r" => "request",
        "s" => "space",
        "t" => "task",
        _ => return Err(Failure::not_found()),
    };
    let (store, link) = read_short(store, short, kind, api).await?;
    let store = &store;
    if link["space"].is_null() {
        if kind != "request" {
            return Err(unsupported(&[kind.to_owned()]));
        }
        let id = link["id"].as_str().ok_or_else(Failure::not_found)?;
        return person_requests::show_request(store, None, id).await;
    }
    if kind == SUGGESTION {
        let namespace = link["namespace"]["slug"]
            .as_str()
            .ok_or_else(Failure::not_found)?;
        let slug = link["space"]["slug"]
            .as_str()
            .ok_or_else(Failure::not_found)?;
        let id = link["id"].as_str().ok_or_else(Failure::not_found)?;
        let space = link_space(store, namespace, slug, api, OPEN_COMMAND).await?;
        return suggestion_and_target(&space, id).await;
    }
    let mut address = canonical_address(store, &link, api)?;
    if matches!(kind, "space" | "knowledge" | "file") {
        address.query.extend(short.query.iter().cloned());
    }
    open_address(store, &address, api).await
}

async fn knowledge_entry(space: &Space, path: &str, revision: Option<i64>) -> Result<Outcome> {
    let entry = entry_only(knowledge::read(space, path, revision).await)?;
    let Some(revision) = revision else {
        return Ok(entry);
    };
    if let Some(notice) = entry.body["not_kept_notice"].as_str().map(str::to_owned) {
        return Ok(entry.with_notice(&notice));
    }
    if entry.body["removed"].is_object() {
        return Ok(entry);
    }
    let current = entry_only(knowledge::read(space, path, None).await)?;
    Ok(later_version(
        entry,
        current.body["version"].as_i64(),
        revision,
    ))
}

async fn file_record(
    space: &Space,
    file: &str,
    (version, comparison): VersionSelection,
) -> Result<Outcome> {
    if let Some(range) = comparison {
        return agent_files::compare_versions(space, file, range).await;
    }
    let read = agent_files::read(space, file, version).await;
    let Some(asked) = version else {
        return read;
    };
    match read {
        Ok(outcome) if is_erased_version(&outcome.body) => {}
        Err(failure) if failure.exit_code() == NOT_FOUND_EXIT => {}
        result => return result.map(|outcome| file_later_version(outcome, version)),
    }
    let current = agent_files::read(space, file, None).await?;
    if is_erased_version(&current.body) {
        return Ok(current);
    }
    let Some(number) = current.body["version"].as_i64() else {
        return Err(Failure::not_found());
    };
    let mut current = current.with_notice(&format!(
        "v{asked} isn't kept. You're reading v{number}, the current version."
    ));
    current.body[LATEST_VERSION] = json!(number);
    Ok(current)
}

fn is_erased_version(body: &Value) -> bool {
    body["tombstone"].is_string() && body["versions"].is_null()
}

async fn task_file_record(
    space: &Space,
    task: &str,
    name: &str,
    selection: VersionSelection,
) -> Result<Outcome> {
    let id = agent_files::file_id_on_task(space, task, name).await?;
    file_record(space, &id, selection).await
}

fn file_later_version(mut outcome: Outcome, version: Option<i64>) -> Outcome {
    let Some(version) = version else {
        return outcome;
    };
    let latest = outcome.body["versions"].as_array().and_then(|versions| {
        versions
            .iter()
            .filter(|entry| entry["tombstone"].is_null())
            .filter_map(|entry| entry["number"].as_i64())
            .max()
    });
    if let Some(latest) = latest {
        outcome.body[LATEST_VERSION] = json!(latest);
    }
    later_version(outcome, latest, version)
}

async fn goal_record(space: &Space, goal: &str, version: Option<i64>) -> Result<Outcome> {
    let outcome = goals::read(space, goal, version).await?;
    let Some(version) = version else {
        return Ok(outcome);
    };
    let current = goals::read(space, goal, None).await?;
    Ok(later_version(
        outcome,
        current.body["terms"]["version"].as_i64(),
        version,
    ))
}

fn later_version(outcome: Outcome, latest: Option<i64>, requested: i64) -> Outcome {
    match latest {
        Some(latest) if latest > requested => {
            let mut outcome =
                outcome.with_notice(&format!("A later version exists: version {latest}."));
            outcome.body[LATEST_VERSION] = json!(latest);
            outcome
        }
        _ => outcome,
    }
}

async fn suggestion_and_target(space: &Space, key: &str) -> Result<Outcome> {
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&["suggestions", key])?,
            None,
        )
        .await?;
    let text = tasks::suggestion_detail(&body);
    let target = match (body["task_id"].as_str(), body["goal_id"].as_str()) {
        (Some(id), _) => tasks::read(space, id).await?,
        (_, Some(id)) => goal_record(space, id, None).await?,
        _ => return Ok(Outcome::text(body, text)),
    };
    Ok(Outcome::text(body, text).followed_by(target))
}

async fn request_and_target(space: &Space, key: &str) -> Result<Outcome> {
    let request = person_requests::show(space, key).await?;
    let target = &request.body["target"];
    let read = match (
        target["kind"].as_str(),
        target["id"].as_str(),
        target["key"].as_str(),
    ) {
        (Some("entry"), Some(id), _) => knowledge::read(space, id, None).await,
        (Some("task"), _, Some(key)) => tasks::read(space, key).await,
        _ => return Ok(request),
    };
    match read {
        Ok(target) => Ok(request.followed_by(target)),
        Err(failure) if failure.exit_code() == NOT_FOUND_EXIT => Ok(request),
        Err(failure) => Err(failure),
    }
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

use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::addressing::{Space, resolve_sign_in};
use crate::agent_shell;
use crate::args::OutputMode;
use crate::constants::{
    CLI_NOTHING_TO_TAKE_BACK, KNOWLEDGE_GROUP, NAMESPACES, TASK_GROUP, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget, WriteTargetKind};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Outcome};
use crate::writes::{WriteKey, bound_elsewhere};

use super::api_path;
use super::knowledge::entry_named;
use super::person_requests::{RequestPlace, placed};
use super::records::{self, RecordKind};
use super::space_members::confirm_list;

/// The one decision a run takes back.
#[derive(TypedBuilder)]
struct Choice {
    target: WriteTarget,
    /// What the prompt calls it.
    named: String,
    confirmation: Confirmation,
}

enum Confirmation {
    Preview,
    Skip,
    TryWrite,
}

pub(super) async fn request(
    store: &Store,
    (supplied, item): (Option<String>, String),
    decision: Option<Uuid>,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "request not-me", None).await;
    }
    let named = records::named(store, supplied.as_deref(), &item, RecordKind::Request).await?;
    let (place, key, current) = placed(&named.store, named.space.as_deref(), &named.item).await?;
    let session = place.session().clone();
    if let Some(bound) = WriteKey::saved_target(&session.store, &session.sign_in).await? {
        return deliver(&session, bound).await;
    }
    let choice = offered((place, &key), current, decision).await?;
    agreed(&session, choice, (yes, mode)).await
}

pub(super) async fn knowledge(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    (version, mark): (Option<i64>, Option<String>),
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "knowledge not-me", None).await;
    }
    let (space, entry, _) =
        entry_named(store, supplied.as_deref(), &entry, KNOWLEDGE_GROUP).await?;
    let session = space.session.clone();
    if let Some(bound) = WriteKey::saved_target(&session.store, &session.sign_in).await? {
        return deliver(&session, bound).await;
    }
    let choice = named_knowledge(space, &entry, (version, mark)).await?;
    agreed(&session, choice, (yes, mode)).await
}

pub(super) async fn task(
    store: &Store,
    (supplied, task): (Option<&str>, &str),
    decision: Uuid,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "task not-me", None).await;
    }
    let named = records::named(store, supplied, task, RecordKind::Task).await?;
    let (space, current) = if named.space.is_none() && records::is_task_id(&named.item) {
        let session = resolve_sign_in(&named.store, TASK_GROUP).await?;
        if let Some(saved) =
            WriteKey::saved_with_target(&session.store, &session.sign_in, None).await?
        {
            return retry_task(&session, saved).await;
        }
        let path = api_path(&[NAMESPACES, &session.sign_in.namespace, TASKS, &named.item])?;
        let current = Http::for_session(&session)?
            .authorized(&session, Method::GET, &path, None)
            .await?;
        let slug = required_text(&current["space"], "slug")?.to_owned();
        let space = Space::builder().session(session).slug(slug).build();
        (space, current)
    } else {
        let (space, item) = Space::task(&named.store, named.space.as_deref(), &named.item).await?;
        let session = space.session.clone();
        if let Some(saved) =
            WriteKey::saved_with_target(&session.store, &session.sign_in, None).await?
        {
            return retry_task(&session, saved).await;
        }
        let path = space.path(&[TASKS, &item])?;
        let current = Http::for_session(&session)?
            .authorized(&session, Method::GET, &path, None)
            .await?;
        (space, current)
    };
    let task_id = required_text(&current, "task_id")?;
    let key = required_text(&current, "key")?;
    let session = space.session.clone();
    let path = by_id(space, &current)
        .await?
        .path(&[TASKS, task_id, NOT_ME])?;
    let target = WriteTarget::builder()
        .id(decision)
        .kind(WriteTargetKind::TaskVerdict)
        .path(Some(path))
        .label(Some(key.to_owned()))
        .build();
    let choice = Choice::builder()
        .target(target)
        .named(format!("verdict {decision} on {key}"))
        .confirmation(Confirmation::Preview)
        .build();
    agreed(&session, choice, (yes, mode)).await
}

async fn retry_task(session: &Session, (write, bound): (WriteKey, WriteTarget)) -> Result<Outcome> {
    send_with_key(session, &write, &bound).await
}

async fn named_knowledge(
    space: Space,
    entry: &str,
    (version, mark): (Option<i64>, Option<String>),
) -> Result<Choice> {
    let path = space.knowledge_path(entry, None)?;
    let current = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    let key = required_text(&current, "key")?;
    match (version, mark) {
        (Some(version), None) => approval(space, &current, (&current["id"], key), version).await,
        (None, Some(mark)) => knowledge_mark(space, &current, (&current["id"], key), mark).await,
        _ => Err(invalid_response()),
    }
}

async fn knowledge_mark(
    space: Space,
    current: &Value,
    (id, key): (&Value, &str),
    mark: String,
) -> Result<Choice> {
    let id = id
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    let path = by_id(space, current)
        .await?
        .knowledge_path(&id.to_string(), Some(NOT_ME))?;
    let target = WriteTarget::builder()
        .id(id)
        .mark(Some(mark))
        .path(Some(path))
        .label(Some(key.to_owned()))
        .build();
    Ok(Choice::builder()
        .target(target)
        .named(format!("the mark on {key}"))
        .confirmation(Confirmation::Preview)
        .build())
}

/// The decision the request's read offers, or the one `--decision` names.
async fn offered(
    (place, key): (RequestPlace, &str),
    current: Option<Value>,
    decision: Option<Uuid>,
) -> Result<Choice> {
    let current = match current {
        Some(current) => current,
        None => place.read(key).await?,
    };
    let label = current["key"].as_str().unwrap_or(key);
    let nothing = || {
        Failure::local(
            CLI_NOTHING_TO_TAKE_BACK,
            format!("{label} has no decision you can take back, so nothing was changed."),
        )
    };
    // A request outside any space never has a relayed decision.
    let RequestPlace::Space(space) = place else {
        return Err(decision.map_or_else(nothing, |_| Failure::not_found()));
    };
    let not_me = request_not_me(&current);
    let available = matches!(not_me["state"].as_str(), Some("available" | "held"));
    if available && decision.is_none() && not_me["operation"] == "not_me_knowledge" {
        let entry = &not_me["entry"];
        let version = not_me["version"].as_i64().ok_or_else(invalid_response)?;
        let entry = (&entry["id"], required_text(entry, "key")?);
        return approval(space, &current, entry, version).await;
    }
    let offered = not_me["decision"]
        .as_str()
        .filter(|_| available)
        .and_then(|id| Uuid::parse_str(id).ok());
    let decision = decision.or(offered).ok_or_else(nothing)?;
    let chosen = offered == Some(decision);
    let named = if chosen {
        format!("{label}'s {}", noun(&current))
    } else {
        format!("Decision {decision}")
    };
    let space = by_id(space, &current).await?;
    let id = required_text(&current, "id")?;
    let path = space.path(&[REQUESTS, id, NOT_ME])?;
    let target = WriteTarget::builder()
        .id(decision)
        .held(if chosen && not_me["state"] == "held" {
            not_me["hold"]["id"].as_str().map(str::to_owned)
        } else {
            None
        })
        .path(Some(path))
        .label(Some(named.clone()))
        .build();
    Ok(Choice::builder()
        .target(target)
        .named(named)
        .confirmation(if chosen && not_me["mode"] == "hold" {
            Confirmation::Skip
        } else if chosen {
            Confirmation::Preview
        } else {
            Confirmation::TryWrite
        })
        .build())
}

fn request_not_me(current: &Value) -> &Value {
    if current["resolution"].is_null() {
        &current["acknowledged"]["not_me"]
    } else {
        &current["resolution"]["not_me"]
    }
}

/// The relayed approval of one version, which always lists what it undoes first.
async fn approval(
    space: Space,
    current: &Value,
    (id, key): (&Value, &str),
    version: i64,
) -> Result<Choice> {
    let id = id
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    let path = by_id(space, current)
        .await?
        .knowledge_path(&id.to_string(), Some(NOT_ME))?;
    let target = WriteTarget::builder()
        .id(id)
        .version(Some(version))
        .path(Some(path))
        .label(Some(key.to_owned()))
        .build();
    Ok(Choice::builder()
        .target(target)
        .named(format!("the approval of {key}'s v{version}"))
        .confirmation(Confirmation::Preview)
        .build())
}

/// The namespace and space by their IDs, so a resend keeps its path after a slug changes.
async fn by_id(space: Space, record: &Value) -> Result<Space> {
    let space_id = required_text(&record["space"], "id")?;
    super::knowledge_health::space_by_ids(&Http::for_session(&space.session)?, &space, space_id)
        .await
}

fn noun(request: &Value) -> &'static str {
    if request["resolution"].is_null() && !request["acknowledged"].is_null() {
        return "acknowledgment";
    }
    match request["resolution"]["decision"].as_str() {
        Some("accept_task" | "accept_goal") => "acceptance",
        Some("answer_request" | "answer_goal") => "answer",
        Some("approve_request" | "approve_knowledge" | "approve_goal") => "approval",
        Some("confirm_goal") => "confirmation",
        Some("not_yet_goal") => "Not yet",
        Some("return_task") => "request for changes",
        Some("decline_request") if request["kind"] == "question" => "dismissal",
        Some("dismiss_knowledge") => "dismissal",
        Some("decline_request" | "decline_task" | "decline_goal" | "decline_knowledge") => {
            "decline"
        }
        _ => "decision",
    }
}

/// A preview never holds a write key while waiting for the person's answer.
async fn agreed(
    session: &Session,
    choice: Choice,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let Choice {
        mut target,
        named,
        confirmation,
    } = choice;
    if !matches!(confirmation, Confirmation::Skip) {
        let answer = match confirmation {
            Confirmation::TryWrite => {
                // An unoffered --decision may succeed without confirmation, so it needs a retry key.
                let write = WriteKey::begin(&session.store, &session.sign_in, None).await?;
                let result = send(session, Some(&write), &target, false).await;
                let exit = result.as_ref().err().map_or(0, Failure::exit_code);
                write.finish(&session.store, exit).await?;
                result
            }
            _ => send(session, None, &target, false).await,
        };
        let preview = match answer {
            Err(Failure::Server { body, .. })
                if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
            {
                body["preview"].clone()
            }
            answered => return Ok(receipt(answered?, &target)),
        };
        confirm_list(preview.clone(), (mode, yes), "", ("Take back", &named))?;
        // A Knowledge approval or mark is confirmed without its preview.
        if target.version.is_none() && target.mark.is_none() {
            target.preview = Some(serde_json::from_value(preview).map_err(|_| invalid_response())?);
        }
    }
    deliver(session, target).await
}

async fn send(
    session: &Session,
    write: Option<&WriteKey>,
    target: &WriteTarget,
    confirmed: bool,
) -> Result<Value> {
    let path = target.path.as_deref().ok_or_else(invalid_response)?;
    let mut input = match (target.version, &target.mark, &target.preview) {
        (Some(version), _, _) => json!({"version": version, "confirm": confirmed}),
        (None, Some(mark), _) => json!({"mark": mark, "confirm": confirmed}),
        (None, None, Some(preview)) => {
            json!({"decision": target.id, "confirm": true, "preview": preview})
        }
        (None, None, None) => json!({"decision": target.id}),
    };
    if let Some(held) = &target.held {
        input["held"] = json!(held);
    }
    let http = Http::for_session(session)?;
    match write {
        Some(write) => http.keyed_decision(session, path, &input, write).await,
        None => {
            http.authorized_without_key(session, Method::POST, path, Some(&input))
                .await
        }
    }
}

async fn deliver(session: &Session, target: WriteTarget) -> Result<Outcome> {
    let write = WriteKey::begin_with_target(&session.store, &session.sign_in).await?;
    let bound = write.bind_target(&session.store, target.clone()).await?;
    // Returns without finishing, which could drop the choice the other run still needs.
    if bound.id != target.id
        || bound.path != target.path
        || bound.version != target.version
        || bound.mark != target.mark
        || bound.preview != target.preview
        || bound.held != target.held
    {
        return Err(bound_elsewhere());
    }
    send_with_key(session, &write, &bound).await
}

async fn send_with_key(
    session: &Session,
    write: &WriteKey,
    bound: &WriteTarget,
) -> Result<Outcome> {
    let result = send(session, Some(write), bound, true)
        .await
        .map(|body| receipt(body, bound));
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(&session.store, exit).await?;
    result
}

/// What was taken back and where that leaves the entry and the request.
fn receipt(body: Value, target: &WriteTarget) -> Outcome {
    if let Some(receipt) = Outcome::recovered_decision(&body) {
        return receipt;
    }
    let label = target.label.as_deref().unwrap_or_default();
    let lines = if matches!(target.kind, WriteTargetKind::TaskVerdict) {
        task_receipt(&body, target.id)
    } else if let Some(version) = target.version {
        let mut lines = vec![format!(
            "The approval of {label}'s v{version} was taken back."
        )];
        let entry = &body["entry"];
        lines.push(if entry["state"] == "removed" {
            format!("{label} is removed.")
        } else {
            format!("{label} is at v{}.", entry["version"])
        });
        let request = &body["request"];
        if request["status"] == "pending" {
            lines.extend(standing(request));
        }
        lines
    } else if target.mark.is_some() {
        vec![format!("The mark on {label} was taken back.")]
    } else {
        let mut lines = vec![request_receipt_line(&body, target.id, label)];
        lines.extend(standing(&body));
        lines
    };
    let lines: Vec<_> = lines.iter().map(|line| output::safe(line)).collect();
    Outcome::text(body, lines.join("\n"))
}

fn request_receipt_line(body: &Value, decision: Uuid, label: &str) -> String {
    // A relayed goal dismissal can have a free-text reason in the request's resolution.
    if let Some(key) = body["key"].as_str()
        && label == format!("{key}'s decline")
    {
        let id = decision.to_string();
        let dismissed = body["taken_back_decisions"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|row| row["id"] == id && row["outcome"] == "Dismissed")
        });
        if dismissed {
            return format!("{key}'s dismissal was taken back.");
        }
    }
    format!("{label} was taken back.")
}

fn task_receipt(body: &Value, decision: Uuid) -> Vec<String> {
    let key = body["key"].as_str().unwrap_or_default();
    let version = &body["version"];
    let mut lines = vec![format!(
        "Verdict {decision} on v{version} of {key} was taken back."
    )];
    let id = decision.to_string();
    if let Some(words) = body["verdicts"]
        .as_array()
        .and_then(|list| list.iter().find(|verdict| verdict["id"] == id))
        .and_then(|verdict| verdict["words"].as_str())
    {
        lines.push(words.to_owned());
    }
    if let Some(review_words) = body["review_words"].as_str() {
        lines.push(format!("v{version} is now: {review_words}"));
    }
    lines
}

fn standing(request: &Value) -> Option<String> {
    let key = request["key"].as_str()?;
    match request["status"].as_str()? {
        "pending" => request["waits_on"]["name"]
            .as_str()
            .map(|name| format!("{key} waits on {name}.")),
        "stale" => Some(format!("{key} is stale.")),
        "resolved" => Some(format!("{key} stays resolved.")),
        _ => None,
    }
}

const NOT_ME: &str = "not-me";
const REQUESTS: &str = "requests";
const TASKS: &str = "tasks";

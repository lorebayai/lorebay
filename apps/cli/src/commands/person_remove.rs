use std::io::{self, IsTerminal, Write};

use chrono::Local;
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing;
use crate::args::OutputMode;
use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, NAMESPACES, PERSON_GROUP, REQUEST_PREVIEW_CHANGED,
    VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Outcome};
use crate::writes::{WriteKey, bound_elsewhere};

use super::api_path;
use super::users::{PeopleScope, people_called};

pub(super) async fn run(
    store: &Store,
    person: Option<String>,
    id: Option<String>,
    (yes, confirmation): (bool, Option<String>),
    mode: OutputMode,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, PERSON_GROUP).await?;
    let given = person
        .as_deref()
        .and_then(|text| Uuid::parse_str(text).ok());
    let id = match id {
        Some(id) => Some(Uuid::parse_str(&id).map_err(|_| Failure::not_found())?),
        None => given,
    };
    if store.agent.is_some() {
        let id = resolve_id(&session, person, id, mode).await?;
        return ask_as_agent(&session, &id).await;
    }
    // A removal sent before keeps its person: the name may be someone else's by now.
    if let Some(sent) = WriteKey::saved_target(store, &session.sign_in).await? {
        return replay_person_remove(store, &session, sent, mode).await;
    }
    let id = resolve_id(&session, person, id, mode).await?;
    if let Some(token) = confirmation {
        return explicit_person_remove(store, &session, &id, token, mode).await;
    }
    ask_and_confirm(&session, &id, (yes, mode)).await
}

async fn replay_person_remove(
    store: &Store,
    session: &Session,
    sent: WriteTarget,
    mode: OutputMode,
) -> Result<Outcome> {
    let id = sent.id.to_string();
    let labels = labels(session, &id).await?;
    let write = WriteKey::begin_with_target(store, &session.sign_in).await?;
    let target = WriteTarget::builder()
        .id(sent.id)
        .confirmation(sent.confirmation.clone())
        .build();
    // Returns without finishing, which could drop the person another run still needs.
    if write.bind_target(store, target).await?.id != sent.id {
        return Err(bound_elsewhere());
    }
    let note = ". That finishes the removal sent before.";
    let result = confirmed(
        session,
        &id,
        &write,
        &labels,
        (Value::Array(Vec::new()), note, sent.confirmation.as_deref()),
    )
    .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(store, exit).await?;
    hint_person_preview_changed(&result, &labels, mode)?;
    result
}

async fn explicit_person_remove(
    store: &Store,
    session: &Session,
    id: &str,
    token: String,
    mode: OutputMode,
) -> Result<Outcome> {
    let labels = labels(session, id).await?;
    let write = WriteKey::begin_with_target(store, &session.sign_in).await?;
    let person = Uuid::parse_str(id).map_err(|_| invalid_response())?;
    let target = WriteTarget::builder()
        .id(person)
        .confirmation(Some(token.clone()))
        .build();
    if write.bind_target(store, target).await?.id != person {
        return Err(bound_elsewhere());
    }
    let result = confirmed(
        session,
        id,
        &write,
        &labels,
        (Value::Array(Vec::new()), "", Some(&token)),
    )
    .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(store, exit).await?;
    hint_person_preview_changed(&result, &labels, mode)?;
    result
}

async fn resolve_id(
    session: &Session,
    person: Option<String>,
    id: Option<Uuid>,
    mode: OutputMode,
) -> Result<String> {
    if let Some(id) = id {
        return Ok(id.to_string());
    }
    let selector = person.unwrap_or_default();
    let matches = people_called(
        &Http::for_session(session)?,
        session,
        &selector,
        PeopleScope::Current,
    )
    .await?;
    only_one(&matches, &selector, mode)
}

async fn ask_as_agent(session: &Session, id: &str) -> Result<Outcome> {
    let body = Http::for_session(session)?
        .authorized(
            session,
            Method::DELETE,
            &person_path(session, id)?,
            Some(&json!({})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, "Person removed."))
}

/// Shows what the removal changes and sends the confirmed removal once agreed.
async fn ask_and_confirm(
    session: &Session,
    id: &str,
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let path = person_path(session, id)?;
    let (reviewed, confirmation) = preview(&http, session, &path).await?;
    let labels = labels(session, id).await?;
    if let Some(refusal) = items(&reviewed).find(|item| item["kind"] == "refusal") {
        // A refusal carries the list itself, so a failure stays one object on standard error.
        print_list(&reviewed, mode, &labels)?;
        let mut body = json!({
            "code": refusal["code"],
            "detail": refusal["sentence"],
            "status": refusal["status"],
            "exit_code": 1,
            "preview": reviewed,
        });
        if !refusal["members"].is_null() {
            body["members"] = refusal["members"].clone();
        }
        return Err(Failure::server(body));
    }
    if yes || !io::stdin().is_terminal() {
        print_list(&reviewed, mode, &labels)?;
        return Err(Failure::local(
            CLI_CANCELLED,
            format!("Confirm with --confirmation {confirmation}"),
        )
        .local_with_confirmation(reviewed, confirmation));
    }
    person_confirm_loop(session, id, &labels, (reviewed, confirmation), mode).await
}

async fn person_confirm_loop(
    session: &Session,
    id: &str,
    labels: &Labels,
    (mut reviewed, mut confirmation): (Value, String),
    mode: OutputMode,
) -> Result<Outcome> {
    let person = Uuid::parse_str(id).map_err(|_| invalid_response())?;
    let mut write: Option<WriteKey> = None;
    loop {
        show_preview(&reviewed, &confirmation, mode, labels)?;
        let (org, name) = (&labels.org, &labels.name);
        if let Err(error) = output::confirm("Remove", &format!("{name} from {org}")) {
            if let Some(key) = write.take() {
                key.finish(&session.store, error.exit_code()).await?;
            }
            return Err(if matches!(mode, OutputMode::Json) {
                error.local_with_confirmation(reviewed, confirmation)
            } else {
                error
            });
        }
        if WriteKey::saved_target(&session.store, &session.sign_in)
            .await?
            .is_some_and(|target| target.id.to_string() != id)
        {
            return Err(bound_elsewhere());
        }
        let key = ensure_person_key(&mut write, session, person, &confirmation).await?;
        match confirmed(
            session,
            id,
            key,
            labels,
            (reviewed.clone(), "", Some(&confirmation)),
        )
        .await
        {
            Ok(outcome) => {
                if let Some(key) = write.take() {
                    key.finish(&session.store, 0).await?;
                }
                return Ok(outcome);
            }
            Err(Failure::Server { ref body, .. })
                if body["code"] == REQUEST_PREVIEW_CHANGED
                    && body["preview"].is_array()
                    && body["confirmation"].is_string() =>
            {
                if !matches!(mode, OutputMode::Json) {
                    output::hint("This changed since you read it.")?;
                }
                reviewed = body["preview"].clone();
                confirmation = body["confirmation"].as_str().unwrap_or_default().to_owned();
            }
            Err(error) => {
                if let Some(key) = write.take() {
                    key.finish(&session.store, error.exit_code()).await?;
                }
                return Err(error);
            }
        }
    }
}

async fn ensure_person_key<'a>(
    slot: &'a mut Option<WriteKey>,
    session: &Session,
    person: Uuid,
    confirmation: &str,
) -> Result<&'a WriteKey> {
    if let Some(key) = slot.as_ref() {
        key.update_target_confirmation(&session.store, confirmation.to_owned())
            .await?;
    } else {
        let key = WriteKey::begin_with_target(&session.store, &session.sign_in).await?;
        let target = WriteTarget::builder()
            .id(person)
            .confirmation(Some(confirmation.to_owned()))
            .build();
        if key.bind_target(&session.store, target).await?.id != person {
            return Err(bound_elsewhere());
        }
        *slot = Some(key);
    }
    slot.as_ref().ok_or_else(invalid_response)
}

fn hint_person_preview_changed(
    result: &Result<Outcome>,
    labels: &Labels,
    mode: OutputMode,
) -> Result<()> {
    if let Err(Failure::Server { body, .. }) = result
        && body["code"] == REQUEST_PREVIEW_CHANGED
        && !matches!(mode, OutputMode::Json)
    {
        output::hint("This changed since you read it.")?;
        print_list(&body["preview"], mode, labels)?;
        if let Some(new_val) = body["confirmation"].as_str() {
            output::hint(&format!("Confirm with --confirmation {new_val}"))?;
        }
    }
    Ok(())
}

fn show_preview(
    preview: &Value,
    confirmation: &str,
    mode: OutputMode,
    labels: &Labels,
) -> Result<()> {
    if matches!(mode, OutputMode::Json) {
        if io::stdin().is_terminal() {
            writeln!(
                io::stderr().lock(),
                "{}",
                json!({"preview": preview, "confirmation": confirmation})
            )?;
        }
        return Ok(());
    }
    print_list(preview, mode, labels)
}

struct Labels {
    org: String,
    name: String,
    actor: String,
    actor_id: String,
}

async fn labels(session: &Session, id: &str) -> Result<Labels> {
    let http = Http::for_session(session)?;
    let namespace = read(&http, session, &[]).await?;
    let actor = required_text(&namespace, "person_id")?;
    Ok(Labels {
        org: required_text(&namespace, "name")?.to_owned(),
        name: person_name(&http, session, id).await?,
        actor: person_name(&http, session, actor).await?,
        actor_id: actor.to_owned(),
    })
}

async fn confirmed(
    session: &Session,
    id: &str,
    write: &WriteKey,
    Labels {
        org, name, actor, ..
    }: &Labels,
    (preview, note, confirmation): (Value, &str, Option<&str>),
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let path = person_path(session, id)?;
    let confirm = match confirmation {
        Some(token) => json!({"confirm": true, "confirmation": token}),
        None => json!({"confirm": true}),
    };
    let call = (Method::DELETE, path.as_str());
    let done = http
        .authorized_keyed(session, call, Some(&confirm), write)
        .await?;
    let day = Local::now().format("%b %-d");
    let sentence = format!("{name} removed from {org} by {actor} · {day}{note}");
    let body = json!({
        "id": id,
        "preview": preview,
        "outcome": done["outcome"],
        "detail": sentence,
    });
    Ok(Outcome::sentence(body, sentence))
}

fn person_path(session: &Session, id: &str) -> Result<String> {
    api_path(&[NAMESPACES, &session.sign_in.namespace, PEOPLE, id])
}

const PEOPLE: &str = "people";

fn only_one(matches: &[Value], selector: &str, mode: OutputMode) -> Result<String> {
    match matches {
        [] => Err(Failure::not_found()),
        [only] => Ok(required_text(only, "id")?.to_owned()),
        several => {
            let mut lines = vec![format!(
                "Several people match {}. Run it again with --id and one of these.",
                output::safe(selector)
            )];
            for person in several {
                lines.push(format!(
                    "{} · {} · @{}",
                    output::safe(required_text(person, "name")?),
                    output::safe(required_text(person, "id")?),
                    output::safe(person["username"].as_str().unwrap_or_default())
                ));
            }
            // A failure's detail prints on one line, so people get the choices above it.
            let detail = if matches!(mode, OutputMode::Json) {
                lines.join("\n")
            } else {
                for line in &lines[1..] {
                    output::hint(line)?;
                }
                lines.swap_remove(0)
            };
            Err(Failure::server(json!({
                "code": VALIDATION_FAILED,
                "detail": detail,
                "exit_code": 2,
            })))
        }
    }
}

async fn read(http: &Http, session: &Session, tail: &[&str]) -> Result<Value> {
    let mut segments = vec![NAMESPACES, session.sign_in.namespace.as_str()];
    segments.extend(tail);
    http.authorized(session, Method::GET, &api_path(&segments)?, None)
        .await
}

async fn people(http: &Http, session: &Session, query: &str) -> Result<Value> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, PEOPLE])?;
    http.authorized(session, Method::GET, &format!("{path}?{query}"), None)
        .await
}

async fn person_name(http: &Http, session: &Session, id: &str) -> Result<String> {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("person_id", id)
        .append_pair("former", "true")
        .finish();
    let page = people(http, session, &query).await?;
    if page["items"][0].is_null() {
        return Err(Failure::not_found());
    }
    Ok(output::safe(required_text(&page["items"][0], "name")?))
}

async fn preview(http: &Http, session: &Session, path: &str) -> Result<(Value, String)> {
    let unconfirmed = json!({"confirm": false});
    match http
        .authorized_without_key(session, Method::DELETE, path, Some(&unconfirmed))
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            let confirmation = body["confirmation"]
                .as_str()
                .ok_or_else(invalid_response)?
                .to_owned();
            Ok((body["preview"].clone(), confirmation))
        }
        Err(error) => Err(error),
        Ok(_) => Err(Failure::local(
            CLI_CONNECTION,
            "The server did not return a confirmation preview.",
        )),
    }
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn print_list(preview: &Value, mode: OutputMode, labels: &Labels) -> Result<()> {
    if matches!(mode, OutputMode::Json) {
        return Ok(());
    }
    output::hint(&format!("Removing {} from {}:", labels.name, labels.org))?;
    let mut ownership = owner_lines(preview, &labels.actor_id);
    for item in items(preview).filter(|item| item["kind"] != "refusal") {
        if item["kind"] == "space_owners" {
            for line in ownership.drain(..) {
                output::hint(&format!("  {line}"))?;
            }
        } else if let Some(line) = describe(item) {
            output::hint(&format!("  {line}"))?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OwnerGroup<'a> {
    owners: Vec<(&'a str, &'a str)>,
    spaces: Vec<String>,
}

fn owner_lines(preview: &Value, viewer: &str) -> Vec<String> {
    let mut groups: Vec<OwnerGroup<'_>> = Vec::new();
    for item in items(preview).filter(|item| item["kind"] == "space_owners") {
        let mut owners: Vec<_> = items(&item["owners"])
            .filter_map(|owner| Some((owner["id"].as_str()?, owner["name"].as_str()?)))
            .collect();
        owners.sort_unstable_by_key(|&(id, _)| id);
        let Some(space) = item["space_name"].as_str().filter(|_| !owners.is_empty()) else {
            continue;
        };
        if let Some(group) = groups.iter_mut().find(|group| {
            group
                .owners
                .iter()
                .map(|&(id, _)| id)
                .eq(owners.iter().map(|&(id, _)| id))
        }) {
            group.spaces.push(output::safe(space));
        } else {
            groups.push(
                OwnerGroup::builder()
                    .owners(owners)
                    .spaces(vec![output::safe(space)])
                    .build(),
            );
        }
    }
    groups
        .into_iter()
        .map(|group| owner_line(group, viewer))
        .collect()
}

fn owner_line(group: OwnerGroup<'_>, viewer: &str) -> String {
    let spaces = and_list(&group.spaces);
    let yours = group.owners.iter().any(|&(id, _)| id == viewer);
    let others: Vec<_> = group
        .owners
        .into_iter()
        .filter(|&(id, _)| id != viewer)
        .map(|(_, name)| output::safe(name))
        .collect();
    match (yours, others.as_slice()) {
        (true, []) => format!("You become the owner of {spaces}"),
        (true, names) => format!(
            "You become an owner of {spaces}, along with {}",
            and_list(names)
        ),
        (false, [name]) => format!("{name} becomes the owner of {spaces}"),
        (false, names) => format!("{} become owners of {spaces}", and_list(names)),
    }
}

pub(super) fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, last] => format!("{first} and {last}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

fn describe(item: &Value) -> Option<String> {
    let count = item["count"].as_u64().unwrap_or_default();
    let space = output::safe(item["space_name"].as_str().unwrap_or_default());
    let line = match item["kind"].as_str() {
        None => output::safe(item.as_str()?),
        Some("agent") => {
            let agent = output::safe(item["agent_name"].as_str().unwrap_or_default());
            let vendor = item["vendor"]["name"]
                .as_str()
                .map(output::safe)
                .filter(|name| !name.is_empty());
            let label = match vendor {
                Some(vendor) => format!("{agent} ({vendor})"),
                None => agent,
            };
            let work = work(item, ["loses it", "lose it"]);
            if work.is_empty() {
                format!("{label} disconnected")
            } else {
                format!("{label} disconnected: {work}")
            }
        }
        Some("private_tasks") => {
            let work = work(item, ["loses its agent", "lose their agent"]);
            if work.is_empty() {
                return None;
            }
            let spaces = number(item, "spaces");
            format!("In {}: {work}", many(spaces, "private space"))
        }
        Some("withdrawn_requests") => {
            let place = if space.is_empty() {
                space
            } else {
                format!(" in {space}")
            };
            format!("{}{place} withdrawn", many(count, "request"))
        }
        Some("requests") => passing(item, count, &space),
        Some("private_requests") => private_requests(item, count),
        Some("outside_requests") => {
            let verb = if count == 1 { "goes" } else { "go" };
            let drawn = if count == 1 { "is" } else { "are" };
            format!(
                "{} outside spaces {verb} to the person the server names next, or {drawn} withdrawn",
                many(count, "request")
            )
        }
        Some("goal") => passing_goal(item, &space),
        Some("private_goals") => private_goals(item),
        Some("private_space_owners") => return private_owner_lines(item),
        Some("credentials") => {
            format!(
                "{} ended",
                many(number(item, "cli_sign_ins"), "CLI sign-in")
            )
        }
        Some(_) => output::safe(&item.to_string()),
    };
    Some(line)
}

fn private_owner_lines(item: &Value) -> Option<String> {
    let yours = number(item, "yours");
    let others = number(item, "spaces").saturating_sub(yours);
    let mut lines = Vec::new();
    if yours > 0 {
        lines.push(format!(
            "You become the owner of {}",
            many(yours, "private space")
        ));
    }
    if others == 1 {
        lines.push("1 private space gets a new owner".to_owned());
    } else if others > 0 {
        lines.push(format!("{others} private spaces get new owners"));
    }
    (!lines.is_empty()).then(|| lines.join(" · "))
}

fn passing(item: &Value, count: u64, space: &str) -> String {
    let requests = many(count, "request");
    let one = count == 1;
    match item["recipient"]["name"].as_str() {
        Some(name) => {
            let verb = if one { "passes" } else { "pass" };
            format!("{requests} in {space} {verb} to {}", output::safe(name))
        }
        None => {
            let verb = if one { "is" } else { "are" };
            format!("{requests} in {space} {verb} left unassigned")
        }
    }
}

fn private_requests(item: &Value, count: u64) -> String {
    // The server counts the unassigned ones apart from those that pass.
    let unassigned = number(item, "unassigned");
    let spaces = many(number(item, "spaces"), "private space");
    let mut parts = Vec::new();
    if count > 0 {
        let verb = if count == 1 { "passes" } else { "pass" };
        let requests = many(count, "request");
        parts.push(format!(
            "{requests} in {spaces} {verb} to each space's Owner"
        ));
    }
    if unassigned > 0 {
        parts.push(format!("{unassigned} left unassigned"));
    }
    parts.join(" · ")
}

fn passing_goal(item: &Value, space: &str) -> String {
    let title = output::safe(item["title"].as_str().unwrap_or_default());
    let recipient = output::safe(item["recipient"]["name"].as_str().unwrap_or_default());
    let username = item["recipient"]["username"]
        .as_str()
        .filter(|name| !name.is_empty());
    let person = match username {
        Some(handle) => format!("{recipient} (@{})", output::safe(handle)),
        None => recipient,
    };
    format!("Goal {title} in {space} passes to {person}")
}

fn private_goals(item: &Value) -> String {
    let goals = number(item, "goals");
    let spaces = many(number(item, "spaces"), "private space");
    let verb = if goals == 1 { "passes" } else { "pass" };
    format!(
        "{} in {spaces} {verb} to each space's Owner",
        many(goals, "goal")
    )
}

fn number(item: &Value, field: &str) -> u64 {
    item[field].as_u64().unwrap_or_default()
}

pub(super) fn many(count: u64, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}

fn work(item: &Value, [one_goal, many_goals]: [&str; 2]) -> String {
    let mut parts = Vec::new();
    let goals = number(item, "goals_released");
    if goals > 0 {
        let verb = if goals == 1 { one_goal } else { many_goals };
        parts.push(format!("{} {verb}", many(goals, "goal")));
    }
    for (field, noun, outcome) in [
        ("tasks_canceled", "started task", "canceled"),
        ("planned_tasks_returned", "planned task", "back to Planned"),
        ("requests_withdrawn", "request", "withdrawn"),
    ] {
        let count = number(item, field);
        if count > 0 {
            parts.push(format!("{} {outcome}", many(count, noun)));
        }
    }
    parts.join(" · ")
}

use std::io::{self, IsTerminal, Write};

use chrono::Local;
use reqwest::Method;
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing;
use crate::args::OutputMode;
use crate::constants::{CLI_CONNECTION, NAMESPACES, PERSON_GROUP, VALIDATION_FAILED};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, required_text};
use crate::output::{self, Outcome};
use crate::writes::WriteKey;

use super::api_path;

pub(super) async fn run(
    store: &Store,
    person: Option<String>,
    id: Option<String>,
    yes: bool,
    mode: OutputMode,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, PERSON_GROUP)?;
    let named = id.or_else(|| {
        person
            .clone()
            .filter(|given| Uuid::parse_str(given).is_ok())
    });
    let (id, already_sent) = match named {
        Some(id) => (id, false),
        None => by_name(store, &session, &person.unwrap_or_default()).await?,
    };
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, PEOPLE, id.as_str()])?;
    let http = Http::new()?;
    let preview = if already_sent {
        Value::Array(Vec::new())
    } else {
        preview(&http, &session, &path).await?
    };
    let namespace = read(&http, &session, &[]).await?;
    let org = required_text(&namespace, "name")?;
    let name = person_name(&http, &session, &id).await?;
    let actor = person_name(&http, &session, required_text(&namespace, "person_id")?).await?;
    if !already_sent {
        print_list(&preview, mode, yes, &format!("Removing {name} from {org}:"))?;
        if let Some(refusal) = items(&preview).find(|item| item["kind"] == "refusal") {
            return Err(Failure::server(json!({
                "code": refusal["code"],
                "detail": refusal["sentence"],
                "status": refusal["status"],
                "exit_code": 1,
                "preview": preview,
            })));
        }
        if !yes {
            output::confirm("Remove", &format!("{name} from {org}")).map_err(|error| {
                if matches!(mode, OutputMode::Json) {
                    error.local_with_preview(preview.clone())
                } else {
                    error
                }
            })?;
        }
    }
    let confirmed = json!({"confirm": true});
    let done = http
        .authorized(&session, Method::DELETE, &path, Some(&confirmed))
        .await?;
    let sentence = format!(
        "{name} removed from {org} by {actor} · {}",
        Local::now().format("%b %-d")
    );
    let body = json!({
        "id": id,
        "preview": preview,
        "outcome": done["outcome"],
        "detail": sentence,
    });
    Ok(Outcome::sentence(body, sentence))
}

const PEOPLE: &str = "people";

/// Finds the one person with this name, and whether an interrupted removal of them is to be resent.
async fn by_name(store: &Store, session: &Session, name: &str) -> Result<(String, bool)> {
    let http = Http::new()?;
    let mut matches = people_named(&http, session, name, false).await?;
    let mut already_sent = false;
    if matches.is_empty() && WriteKey::has_pending(store, &session.sign_in, None).await? {
        matches = people_named(&http, session, name, true).await?;
        already_sent = true;
    }
    match matches.as_slice() {
        [] => Err(Failure::not_found()),
        [only] => Ok((required_text(only, "id")?.to_owned(), already_sent)),
        several => {
            let mut lines = vec![format!(
                "Several people are named {}. Run it again with --id and one of these.",
                output::safe(name)
            )];
            for person in several {
                lines.push(format!(
                    "{} · {} · @{}",
                    output::safe(required_text(person, "name")?),
                    output::safe(required_text(person, "id")?),
                    output::safe(person["username"].as_str().unwrap_or_default())
                ));
            }
            Err(Failure::server(json!({
                "code": VALIDATION_FAILED,
                "detail": lines.join("\n"),
                "exit_code": 2,
            })))
        }
    }
}

async fn people_named(
    http: &Http,
    session: &Session,
    name: &str,
    former: bool,
) -> Result<Vec<Value>> {
    let wanted = name.to_lowercase();
    let mut found = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("find", name);
        query.append_pair("former", &former.to_string());
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let page = people(http, session, &query.finish()).await?;
        let matching = items(&page["items"]).filter(|person| {
            person["name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase() == wanted)
        });
        found.extend(matching.cloned());
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Ok(found);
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

async fn preview(http: &Http, session: &Session, path: &str) -> Result<Value> {
    let unconfirmed = json!({"confirm": false});
    match http
        .authorized_without_key(session, Method::DELETE, path, Some(&unconfirmed))
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(body["preview"].clone())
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

fn print_list(preview: &Value, mode: OutputMode, yes: bool, heading: &str) -> Result<()> {
    if matches!(mode, OutputMode::Json) {
        if !yes && io::stdin().is_terminal() {
            writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
        }
        return Ok(());
    }
    output::hint(heading)?;
    for item in items(preview).filter(|item| item["kind"] != "refusal") {
        if let Some(line) = describe(item) {
            output::hint(&format!("  {line}"))?;
        }
    }
    Ok(())
}

fn describe(item: &Value) -> Option<String> {
    let count = item["count"].as_u64().unwrap_or_default();
    let space = output::safe(item["space_name"].as_str().unwrap_or_default());
    let line = match item["kind"].as_str() {
        None => output::safe(item.as_str()?),
        Some("agent") => {
            let agent = output::safe(item["agent_name"].as_str().unwrap_or_default());
            let work = work(item, ["loses it", "lose it"]);
            if work.is_empty() {
                format!("{agent} disconnected")
            } else {
                format!("{agent} disconnected: {work}")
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
            format!("{} in {space} withdrawn", many(count, "request"))
        }
        Some("requests") => passing(item, count, &space),
        Some("private_requests") => private_requests(item, count),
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

fn number(item: &Value, field: &str) -> u64 {
    item[field].as_u64().unwrap_or_default()
}

fn many(count: u64, noun: &str) -> String {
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

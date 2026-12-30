use std::io::{self, Read, Seek, SeekFrom, Write};
use std::str;

use reqwest::header::HeaderMap;
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use url::form_urlencoded;

use crate::addressing;
use crate::args::{AuditActorFilter, AuditCommand};
use crate::constants::{
    AUDIT_GROUP, AUDIT_LOG_SURFACE, CLI_USAGE, HIDDEN_EVENTS_HEADER, HIDDEN_PRIVATE_SPACES_HEADER,
    NAMESPACES,
};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{self, Http};
use crate::output::{self, Outcome};

use super::{
    Listing, api_path, display_field, display_time, display_value, page_outcome, read_page,
};

pub(super) async fn run(command: AuditCommand, store: &Store, json: bool) -> Result<Outcome> {
    let AuditCommand::List {
        person,
        actor,
        kind,
        from,
        to,
        csv,
        page,
    } = command;
    if csv && json {
        return Err(Failure::local(
            CLI_USAGE,
            "--csv cannot be used with --json.",
        ));
    }
    let session = addressing::resolve_sign_in_for_surface(store, AUDIT_GROUP, AUDIT_LOG_SURFACE)?;
    let namespace = &session.sign_in.namespace;
    let query = audit_query(person, actor, kind, from, to);
    let path = api_path(&[NAMESPACES, namespace, "audit-events"])?;
    if csv {
        let query = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&query)
            .finish();
        let response = Http::new()?
            .csv(&session, &format!("{path}?{query}"))
            .await?;
        return export(response).await;
    }
    let listing = Listing::builder()
        .path(path)
        .command(audit_next_command(&session.sign_in.slug, &query))
        .query(query)
        .columns(vec!["Time", "Actor", "Kind", "Target", "Space"])
        .fields(vec!["occurred_at", "actor", "kind", "target", "space"])
        .display_field(audit_field as fn(&Value, &str) -> String)
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let mut outcome = page_outcome(&listing, &body)?;
    if let Some(hidden) = body.get("hidden").filter(|value| value.is_object()) {
        let events = hidden["events"]
            .as_u64()
            .ok_or_else(http::invalid_response)?;
        let spaces = hidden["private_spaces"]
            .as_u64()
            .ok_or_else(http::invalid_response)?;
        if let Value::Array(items) = &mut outcome.body {
            items.push(json!({"hidden": hidden}));
        }
        if events > 0 {
            outcome = outcome.with_human_footer(format_hidden_count(events, spaces));
        }
    }
    Ok(outcome)
}

fn audit_query(
    person: Option<String>,
    actor: Option<AuditActorFilter>,
    kinds: Vec<String>,
    from: Option<String>,
    to: Option<String>,
) -> Vec<(&'static str, String)> {
    let mut query = Vec::new();
    for (name, value) in [
        ("person", person),
        ("actor", actor.map(|actor| actor.as_str().to_owned())),
        ("from", from.map(|value| expand_date_bound(&value, false))),
        ("to", to.map(|value| expand_date_bound(&value, true))),
    ] {
        if let Some(value) = value {
            query.push((name, value));
        }
    }
    query.extend(kinds.into_iter().map(|kind| ("kind", kind)));
    query
}

fn expand_date_bound(raw: &str, end_of_day: bool) -> String {
    if raw.len() == 10
        && raw.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 4 | 7) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    {
        let time = if end_of_day {
            "23:59:59.999Z"
        } else {
            "00:00:00.000Z"
        };
        format!("{raw}T{time}")
    } else {
        raw.to_owned()
    }
}

fn audit_next_command(namespace: &str, query: &[(&str, String)]) -> String {
    let mut command = format!("audit list --namespace {}", output::shell_word(namespace));
    for (name, value) in query {
        command.push_str(&format!(" --{name} {}", output::shell_word(value)));
    }
    command
}

fn format_hidden_count(events: u64, private_spaces: u64) -> String {
    let event = if events == 1 { "event" } else { "events" };
    let space = if private_spaces == 1 {
        "space"
    } else {
        "spaces"
    };
    format!("{events} {event} in {private_spaces} private {space}")
}

fn parse_hidden_header(headers: &HeaderMap, name: &str) -> Result<u64> {
    let raw = headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|raw| !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(http::invalid_response)?;
    raw.parse().map_err(|_| http::invalid_response())
}

async fn export(mut response: reqwest::Response) -> Result<Outcome> {
    let events = parse_hidden_header(response.headers(), HIDDEN_EVENTS_HEADER)?;
    let spaces = parse_hidden_header(response.headers(), HIDDEN_PRIVATE_SPACES_HEADER)?;
    let expected = response.content_length();
    let mut spool = NamedTempFile::new().map_err(spool_error)?;
    let mut length = 0;
    let url = response.url().clone();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|error| Failure::connection(error.with_url(url.clone())))?
    {
        spool.write_all(&bytes).map_err(spool_error)?;
        length += bytes.len() as u64;
    }
    if expected.is_some_and(|expected| expected != length) {
        return Err(http::invalid_response());
    }
    spool.flush().map_err(spool_error)?;
    spool.seek(SeekFrom::Start(0)).map_err(spool_error)?;
    read_utf8_spool(&mut spool, |_| Ok(()))?;
    spool.seek(SeekFrom::Start(0)).map_err(spool_error)?;
    let mut stdout = io::stdout().lock();
    read_utf8_spool(&mut spool, |chunk| {
        stdout.write_all(output::csv(chunk).as_bytes())?;
        Ok(())
    })?;
    stdout.flush()?;
    if events > 0 {
        output::hint(&format_hidden_count(events, spaces))?;
    }
    Ok(Outcome::streamed())
}

fn read_utf8_spool(
    spool: &mut impl Read,
    mut on_chunk: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let mut buffer = [0_u8; 8192];
    let mut pending = 0;
    loop {
        let read = spool.read(&mut buffer[pending..]).map_err(spool_error)?;
        let filled = pending + read;
        if filled == 0 {
            return Ok(());
        }
        match str::from_utf8(&buffer[..filled]) {
            Ok(text) => {
                on_chunk(text)?;
                pending = 0;
            }
            Err(error) if error.error_len().is_some() || read == 0 => {
                return Err(http::invalid_response());
            }
            Err(error) => {
                let valid = str::from_utf8(&buffer[..error.valid_up_to()])
                    .map_err(|_| http::invalid_response())?;
                on_chunk(valid)?;
                pending = filled - error.valid_up_to();
                buffer.copy_within(error.valid_up_to()..filled, 0);
            }
        }
        if read == 0 {
            return Ok(());
        }
    }
}

fn spool_error(error: io::Error) -> Failure {
    Failure::local(
        CLI_USAGE,
        format!("Could not spool the CSV response: {error}"),
    )
}

fn audit_field(item: &Value, field: &str) -> String {
    let named = |value: &Value| {
        value["name"]
            .as_str()
            .or_else(|| value["id"].as_str())
            .unwrap_or("")
            .to_owned()
    };
    let marked = |value: &Value, label: String| {
        if value["former"] == true {
            format!("{label}, former member")
        } else {
            label
        }
    };
    let person = |value: &Value| marked(value, named(value));
    match field {
        "actor" => {
            let actor = &item["actor"];
            match actor["kind"].as_str() {
                Some("agent") => {
                    format!("{} ({})", named(&actor["agent"]), person(&actor["sponsor"]))
                }
                Some("token") => format!(
                    "{} via token {}",
                    person(&actor["person"]),
                    named(&actor["token"])
                ),
                Some("lorebay") => "Lorebay".to_owned(),
                Some("operator") => format!(
                    "Operator {} ({})",
                    actor["name"].as_str().unwrap_or(""),
                    actor["reason"].as_str().unwrap_or("")
                ),
                _ => person(&actor["person"]),
            }
        }
        "space" => ["name", "slug", "id"]
            .iter()
            .find_map(|field| item["space"][field].as_str())
            .unwrap_or("")
            .to_owned(),
        "target" if item["target"].is_object() => {
            let target = &item["target"];
            let text = ["key", "name", "short_link"]
                .iter()
                .filter_map(|field| target[field].as_str().filter(|value| !value.is_empty()))
                .collect::<Vec<_>>()
                .join(" · ");
            let label = if text.is_empty() {
                format!(
                    "{}:{}",
                    display_value(&target["kind"]),
                    display_value(&target["id"])
                )
            } else {
                text
            };
            marked(target, label)
        }
        "occurred_at" => display_time(&item[field]),
        "target" => String::new(),
        _ => display_field(item, field),
    }
}

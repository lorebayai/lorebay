use std::sync::OnceLock;

use chrono::{DateTime, Local, NaiveDate, TimeDelta, Utc};
use reqwest::Method;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Position, Url};

use crate::args::{OutputMode, Page};
use crate::constants::{CLI_CONNECTION, CLI_USAGE};
use crate::credentials::Session;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Outcome, Table};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Paging {
    Grouped,
    Single,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Listing {
    pub path: String,
    pub command: String,
    pub columns: Vec<&'static str>,
    pub fields: Vec<&'static str>,
    #[builder(default = display_field)]
    pub display_field: fn(&Value, &str) -> String,
    #[builder(default = Vec::new())]
    pub query: Vec<(&'static str, String)>,
    #[builder(default = Paging::Single)]
    pub paging: Paging,
    #[builder(default = Vec::new())]
    pub multiline_columns: Vec<usize>,
}

pub(crate) fn api_path(segments: &[&str]) -> Result<String> {
    if segments
        .iter()
        .any(|segment| matches!(*segment, "" | "." | ".."))
    {
        return Err(Failure::local(
            CLI_USAGE,
            "Path arguments must not be empty, '.' or '..'.",
        ));
    }
    let mut url = Url::parse(API_ROOT)
        .map_err(|_| Failure::local(CLI_USAGE, "Could not construct the API path."))?;
    url.path_segments_mut()
        .map_err(|_| Failure::local(CLI_USAGE, "Invalid API path."))?
        .pop_if_empty()
        .extend(segments);
    Ok(url.path().to_owned())
}

pub(crate) async fn list_page(session: &Session, page: Page, listing: Listing) -> Result<Outcome> {
    let body = read_page(session, &page, &listing).await?;
    page_outcome(&listing, &body)
}

pub(crate) async fn list_page_with_total(
    session: &Session,
    page: Page,
    mode: OutputMode,
    listing: Listing,
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let body = get_page(&http, session, &listing, page.after.as_deref(), None).await?;
    let outcome = page_outcome(&listing, &body)?;
    if !matches!(mode, OutputMode::Human)
        || (outcome.next.is_none() && outcome.grouped_next.is_empty())
    {
        return Ok(outcome);
    }
    let items = body["items"].as_array().map_or(&[][..], Vec::as_slice);
    let only = body["groups"]
        .is_null()
        .then(|| items.first().and_then(|item| item["group"].as_str()))
        .flatten();
    let fallback = match (listing.paging, body["total"].is_u64(), &body["groups"]) {
        (Paging::Single, true, _) | (Paging::Grouped, _, Value::Array(_)) => None,
        (Paging::Grouped, _, _) if only.is_none() => None,
        _ if page.after.is_some() => get_page(&http, session, &listing, None, Some("1"))
            .await
            .ok(),
        _ => None,
    };
    let source = fallback.as_ref().unwrap_or(&body);
    Ok(footers(outcome, listing.paging, source, items, only))
}

pub(crate) fn shown_of_total(group: Option<&str>, shown: usize, total: u64) -> String {
    match group {
        Some(group) => format!("{group}: {shown} of {total} shown."),
        None => format!("{shown} of {total} shown."),
    }
}

pub(crate) async fn read_page(session: &Session, page: &Page, listing: &Listing) -> Result<Value> {
    get_page(
        &Http::for_session(session)?,
        session,
        listing,
        page.after.as_deref(),
        None,
    )
    .await
}

pub(crate) fn page_outcome(listing: &Listing, body: &Value) -> Result<Outcome> {
    let items = body["items"]
        .as_array()
        .ok_or_else(|| Failure::local(CLI_CONNECTION, "The server returned an invalid list."))?;
    let rows: Vec<_> = items
        .iter()
        .map(|item| {
            listing
                .fields
                .iter()
                .map(|field| (listing.display_field)(item, field))
                .collect::<Vec<_>>()
        })
        .collect();
    let next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    let mut outcome = Outcome::list(
        items.clone(),
        Table::builder()
            .columns(listing.columns.clone())
            .rows(rows)
            .multiline_columns(listing.multiline_columns.clone())
            .build(),
    );
    outcome.delivery = output::extract_delivery(body);
    outcome.notice = output::extract_notice(body);
    outcome.next = next;
    if items
        .first()
        .is_some_and(|item| item.get("id").is_none() && item["say"].is_string())
    {
        let lines = items
            .iter()
            .filter_map(|item| item["say"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        outcome.human = Outcome::sentence(Value::Null, lines).human;
    }
    if matches!(listing.paging, Paging::Grouped) {
        let grouped_next = group_pages(body, &listing.command);
        match grouped_next.as_slice() {
            [(_, command)] => outcome.next = Some(command.clone()),
            _ => outcome.grouped_next = grouped_next,
        }
    }
    Ok(outcome)
}

/// An age in its largest whole unit, at least a minute.
pub(crate) fn format_age(age: TimeDelta) -> String {
    if age.num_days() > 0 {
        format!("{} d", age.num_days())
    } else if age.num_hours() > 0 {
        format!("{} h", age.num_hours())
    } else {
        format!("{} min", age.num_minutes().max(1))
    }
}

pub(crate) fn display_field(item: &Value, field: &str) -> String {
    display_value(&item[field])
}

pub(crate) fn display_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

/// A person's name, marked when the read says they left the organization.
pub(crate) fn person_name(name: &Value, left: bool) -> String {
    let name = display_value(name);
    if left {
        format!("{name} · former member")
    } else {
        name
    }
}

pub(super) fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|date| date.format("%Y-%m-%d").to_string() == text)
}

static AGENT_CLOCKS: OnceLock<()> = OnceLock::new();

pub(crate) fn use_agent_clocks() {
    let _ = AGENT_CLOCKS.set(());
}

pub(crate) fn is_agent_clocks() -> bool {
    AGENT_CLOCKS.get().is_some()
}

pub(crate) fn display_time(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(raw) => DateTime::parse_from_rfc3339(raw).map_or_else(
            |_| raw.clone(),
            |time| {
                if is_agent_clocks() {
                    format!(
                        "{} UTC",
                        time.with_timezone(&Utc).format("%b %-d, %-I:%M %p")
                    )
                } else {
                    time.with_timezone(&Local)
                        .format("%b %-d, %-I:%M %p")
                        .to_string()
                }
            },
        ),
        value => value.to_string(),
    }
}

pub(crate) fn display_day(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(raw) => DateTime::parse_from_rfc3339(raw).map_or_else(
            |_| raw.clone(),
            |time| {
                if is_agent_clocks() {
                    time.with_timezone(&Utc).format("%b %-d").to_string()
                } else {
                    time.with_timezone(&Local).format("%b %-d").to_string()
                }
            },
        ),
        value => value.to_string(),
    }
}

const API_ROOT: &str = "http://localhost/v1/";

pub(crate) fn next_page(command: &str, cursor: &str) -> String {
    format!("lorebay {command} --after {}", output::shell_word(cursor))
}

async fn get_page(
    http: &Http,
    session: &Session,
    listing: &Listing,
    cursor: Option<&str>,
    limit: Option<&str>,
) -> Result<Value> {
    let mut url = Url::parse(API_ROOT)
        .and_then(|url| url.join(&listing.path))
        .map_err(|_| Failure::local(CLI_USAGE, "Could not construct the list path."))?;
    for (name, value) in &listing.query {
        url.query_pairs_mut().append_pair(name, value);
    }
    for (name, value) in [("cursor", cursor), ("limit", limit)] {
        if let Some(value) = value {
            url.query_pairs_mut().append_pair(name, value);
        }
    }
    http.authorized(session, Method::GET, &url[Position::BeforePath..], None)
        .await
}

fn group_pages(body: &Value, command: &str) -> Vec<(String, String)> {
    body["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let name = group["group"].as_str()?;
            let cursor = group["next_cursor"]
                .as_str()
                .filter(|cursor| !cursor.is_empty())?;
            Some((name.to_owned(), next_page(command, cursor)))
        })
        .collect()
}

fn footers(
    mut outcome: Outcome,
    paging: Paging,
    source: &Value,
    items: &[Value],
    only: Option<&str>,
) -> Outcome {
    if matches!(paging, Paging::Single) {
        if let Some(total) = source["total"].as_u64().filter(|&n| n > items.len() as u64) {
            outcome = outcome.with_human_footer(shown_of_total(None, items.len(), total));
        }
        return outcome;
    }
    for group in source["groups"].as_array().into_iter().flatten() {
        let (Some(name), Some(total)) = (group["group"].as_str(), group["count"].as_u64()) else {
            continue;
        };
        let more = group["next_cursor"].as_str().is_some_and(|c| !c.is_empty());
        let shown = match only {
            Some(one) if one == name => items.len(),
            None if more => items
                .iter()
                .filter(|i| i["group"].as_str() == Some(name))
                .count(),
            _ => continue,
        };
        if total > shown as u64 {
            outcome = outcome.with_human_footer(shown_of_total(Some(name), shown, total));
        }
    }
    outcome
}

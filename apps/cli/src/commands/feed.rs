use chrono::{DateTime, Datelike, Local, TimeDelta, TimeZone, Utc};
use reqwest::Method;
use serde_json::Value;
use url::form_urlencoded;

use crate::addressing::{Space, resolve_sign_in};
use crate::args::{FeedCommand, FeedList};
use crate::constants::{CLI_USAGE, FEED_GROUP, FEED_SURFACE, NAMESPACES};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome};

use super::pages::parse_date;
use super::search::Lines;
use super::{api_path, display_time, display_value, shown_of_total, unsupported};

pub(super) async fn run(command: FeedCommand, store: &Store) -> Result<Outcome> {
    let FeedCommand::List(options) = command;
    let space = match options.space.as_deref() {
        Some(input) => Some(Space::resolve(store, input, FEED_GROUP).await?),
        None => None,
    };
    let session = match &space {
        Some(space) => space.session.clone(),
        None => resolve_sign_in(store, FEED_GROUP).await?,
    };
    if !session.sign_in.lists(FEED_SURFACE) {
        return Err(unsupported(&[FEED_GROUP.to_owned()]));
    }
    let since = options.since.as_deref().map(parse_since).transpose()?;
    let query = feed_query(
        &options,
        space.as_ref(),
        since.as_ref().map(|(utc, _)| utc.as_str()),
    );
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, FEED_GROUP])?;
    let body = Http::for_session(&session)?
        .authorized(&session, Method::GET, &format!("{path}?{query}"), None)
        .await?;
    render_page(
        &options,
        space.as_ref(),
        &session.sign_in.slug,
        &body,
        since.as_ref().map(|(_, label)| label.as_str()),
    )
}

// The CLI Feed contract fixes each page at 20 cards.
const PAGE_LIMIT: &str = "20";

fn feed_query(options: &FeedList, space: Option<&Space>, since: Option<&str>) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("limit", PAGE_LIMIT);
    if let Some(space) = space {
        query.append_pair("space", space.reference());
    }
    for (name, value) in filters(options) {
        let value = if name == "since" {
            since.map_or_else(|| value.clone(), str::to_owned)
        } else {
            value
        };
        query.append_pair(name, &value);
    }
    for (name, value) in [
        ("before", &options.before),
        ("before_card", &options.before_card),
    ] {
        if let Some(value) = value {
            query.append_pair(name, value);
        }
    }
    query.finish()
}

fn render_page(
    options: &FeedList,
    space: Option<&Space>,
    namespace: &str,
    body: &Value,
    label: Option<&str>,
) -> Result<Outcome> {
    let items = body["items"].as_array().ok_or_else(invalid_response)?;
    let place = if space.is_some() {
        &body["space"]
    } else {
        &body["namespace"]
    };
    let name = display_value(&place["name"]);
    if items.is_empty() {
        return Ok(Outcome::list(
            Vec::new(),
            Lines(vec![empty(options, &name, label)]),
        ));
    }
    let since = label.map_or_else(String::new, |label| format!(" since {label}"));
    let mut outcome = Outcome::list(items.clone(), Lines(card_lines(items, space)))
        .with_human_header(format!("What changed in {name}{since}, newest first"));
    if !body["next_before"].is_null() {
        outcome.next = Some(next_command(
            options,
            space,
            namespace,
            &body["next_before"],
        )?);
        outcome = outcome.with_human_footer(shown_of_total(
            None,
            items.len(),
            body["total"].as_u64().ok_or_else(invalid_response)?,
        ));
    }
    Ok(outcome)
}

fn filters(options: &FeedList) -> Vec<(&'static str, String)> {
    let mut filters: Vec<_> = [
        ("goal", &options.goal),
        ("agent", &options.agent),
        ("person", &options.person),
    ]
    .into_iter()
    .filter_map(|(name, value)| value.clone().map(|value| (name, value)))
    .collect();
    filters.extend(options.kind.iter().cloned().map(|kind| ("kind", kind)));
    if let Some(since) = &options.since {
        filters.push(("since", since.clone()));
    }
    filters
}

fn parse_since(text: &str) -> Result<(String, String)> {
    let invalid = || Failure::local(CLI_USAGE, "Give --since as YYYY-MM-DD or an RFC 3339 time.");
    if let Some(date) = parse_date(text) {
        let midnight = date.and_hms_opt(0, 0, 0).ok_or_else(invalid)?;
        let local = (0..=TimeDelta::days(1).num_minutes())
            .filter_map(|minutes| midnight.checked_add_signed(TimeDelta::minutes(minutes)))
            .find_map(|time| Local.from_local_datetime(&time).earliest())
            .ok_or_else(invalid)?;
        let format = if date.year() == Local::now().year() {
            "%b %-d"
        } else {
            "%b %-d, %Y"
        };
        return Ok((
            local.with_timezone(&Utc).to_rfc3339(),
            date.format(format).to_string(),
        ));
    }
    let time = DateTime::parse_from_rfc3339(text).map_err(|_| invalid())?;
    Ok((
        time.with_timezone(&Utc).to_rfc3339(),
        display_time(&Value::String(text.to_owned())),
    ))
}

fn next_command(
    options: &FeedList,
    space: Option<&Space>,
    namespace: &str,
    before: &Value,
) -> Result<String> {
    let scope = space.map_or_else(
        || format!("--namespace {}", output::shell_word(namespace)),
        |space| format!("--space {}", space.argument()),
    );
    let mut command = format!("lorebay feed list {scope}");
    for (name, value) in filters(options) {
        command.push_str(&format!(" --{name} {}", output::shell_word(&value)));
    }
    let at = before["at"].as_str().ok_or_else(invalid_response)?;
    command.push_str(&format!(" --before {}", output::shell_word(at)));
    if let Some(card) = before["card"].as_str() {
        command.push_str(&format!(" --before-card {}", output::shell_word(card)));
    }
    Ok(command)
}

fn card_lines(items: &[Value], space: Option<&Space>) -> Vec<String> {
    let mut lines = Vec::new();
    for item in items {
        let record = &item["record"];
        let name = display_value(&item["space"]["name"]);
        let anchor = if record["kind"] == "space" {
            format!("{name} · outside any goal or task")
        } else {
            let review = match record["review"].as_str() {
                Some("changes_requested") => Some("returned"),
                review => review,
            };
            let state = review.or_else(|| record["state"].as_str());
            let mut parts: Vec<_> = [
                record["key"].as_str(),
                record["title"].as_str(),
                state,
                record["short_link"].as_str(),
            ]
            .into_iter()
            .flatten()
            .filter(|value| !value.is_empty())
            .collect();
            if space.is_none() {
                parts.push(&name);
            }
            parts.join(" · ")
        };
        lines.push(anchor);
        for line in item["lines"].as_array().into_iter().flatten() {
            lines.push(format!(
                "  {} · {}",
                display_value(&line["text"]),
                display_time(&line["at"])
            ));
        }
    }
    lines
}

fn empty(options: &FeedList, name: &str, since: Option<&str>) -> String {
    if options.goal.is_some()
        || options.agent.is_some()
        || options.person.is_some()
        || !options.kind.is_empty()
        || options.before.is_some()
    {
        return "Nothing matches these options.".to_owned();
    }
    let place = if options.space.is_some() {
        name
    } else {
        "your spaces"
    };
    since.map_or_else(
        || format!("Nothing has happened in {place} yet."),
        |label| format!("Nothing changed in {place} since {label}."),
    )
}

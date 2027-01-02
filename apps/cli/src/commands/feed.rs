use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Local, TimeDelta, TimeZone, Utc};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing::{self, Space, resolve_sign_in};
use crate::agent_shell;
use crate::args::{FeedCommand, FeedList, OutputMode, Page};
use crate::constants::{
    CALLER_PERSON_ONLY, CLI_USAGE, FEED_GROUP, FEED_SURFACE, MUTES_SURFACE, NAMESPACES,
    NOT_FOUND_EXIT, SPACES,
};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Outcome, Table};

use super::pages::{next_page, parse_date};
use super::records::canonical_key;
use super::search::Lines;
use super::{api_path, display_time, display_value, shown_of_total, unsupported};

const MUTES: &str = "mutes";

pub(super) async fn run(command: FeedCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    if !matches!(command, FeedCommand::List(_))
        && let Some(agent) = &store.agent
    {
        addressing::resolve_sign_in_for_surface(store, FEED_GROUP, MUTES_SURFACE).await?;
        let sponsor = agent_shell::read_names(store, agent).await?.sponsor_name;
        return Err(Failure::local(
            CALLER_PERSON_ONLY,
            format!(
                "lorebay feed runs only as a person. Ask {sponsor} to run it from their own CLI sign-in."
            ),
        ));
    }
    match command {
        FeedCommand::List(options) => list(*options, store).await,
        FeedCommand::Mutes(page) => mutes(store, &page, mode).await,
        FeedCommand::AddMute { target, space } => add_mute(store, &target, space.as_deref()).await,
        FeedCommand::RemoveMute { mute } => remove_mute(store, &mute).await,
    }
}

async fn list(options: FeedList, store: &Store) -> Result<Outcome> {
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

async fn mutes(store: &Store, page: &Page, mode: OutputMode) -> Result<Outcome> {
    let session = addressing::resolve_sign_in_for_surface(store, FEED_GROUP, MUTES_SURFACE).await?;
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, FEED_GROUP, MUTES])?;
    let url = match &page.after {
        Some(after) => {
            let query = form_urlencoded::Serializer::new(String::new())
                .append_pair("cursor", after)
                .finish();
            format!("{path}?{query}")
        }
        None => path,
    };
    let body = Http::for_session(&session)?
        .authorized(&session, Method::GET, &url, None)
        .await?;
    let items = body["items"].as_array().ok_or_else(invalid_response)?;
    let next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| {
            next_page(
                &format!(
                    "feed mutes --namespace {}",
                    output::shell_word(&session.sign_in.slug)
                ),
                cursor,
            )
        });
    let notice = output::extract_notice(&body);
    if items.is_empty() {
        let mut outcome = Outcome::list(Vec::new(), Lines(vec!["Nothing is muted.".to_owned()]));
        outcome.next = next;
        outcome.notice = notice;
        return Ok(outcome);
    }
    if matches!(mode, OutputMode::Json) {
        let mut outcome = Outcome::list(items.clone(), Lines(Vec::new()));
        outcome.next = next;
        outcome.notice = notice;
        return Ok(outcome);
    }
    render_mutes_table(&session, items, next, notice).await
}

async fn render_mutes_table(
    session: &Session,
    items: &[Value],
    next: Option<String>,
    notice: Option<String>,
) -> Result<Outcome> {
    let labels = resolve_mute_labels(session, items).await?;
    let rows: Vec<_> = items
        .iter()
        .map(|item| {
            let kind = display_value(&item["target"]["kind"]);
            let target_id = display_value(&item["target"]["id"]);
            let target = labels.get(&target_id).cloned().unwrap_or(target_id);
            vec![target, kind, display_value(&item["id"])]
        })
        .collect();
    let mut outcome = Outcome::list(
        items.to_vec(),
        Table::builder()
            .columns(vec!["Target", "Kind", "ID"])
            .rows(rows)
            .build(),
    );
    outcome.next = next;
    outcome.notice = notice;
    Ok(outcome)
}

async fn resolve_mute_labels(
    session: &Session,
    items: &[Value],
) -> Result<HashMap<String, String>> {
    let mut labels = HashMap::new();
    let has_agent = items.iter().any(|item| item["target"]["kind"] == "agent");
    if has_agent {
        for agent in load_all_member_agents(session).await? {
            labels.insert(agent.id, agent.name);
        }
    }
    for item in items {
        if item["target"]["kind"] != "goal" {
            continue;
        }
        let Some(goal_id) = item["target"]["id"].as_str() else {
            continue;
        };
        if labels.contains_key(goal_id) {
            continue;
        }
        let Some(space_id) = item["target"]["space"].as_str() else {
            continue;
        };
        let path = api_path(&[
            NAMESPACES,
            &session.sign_in.namespace,
            SPACES,
            space_id,
            "goals",
            goal_id,
        ])?;
        match Http::for_session(session)?
            .authorized(session, Method::GET, &path, None)
            .await
        {
            Ok(goal) => {
                labels.insert(goal_id.to_owned(), format_goal_label(&goal));
            }
            Err(error) if error.exit_code() == NOT_FOUND_EXIT => {}
            Err(error) => return Err(error),
        }
    }
    Ok(labels)
}

async fn add_mute(store: &Store, target: &str, space: Option<&str>) -> Result<Outcome> {
    let (session, payload, label) = resolve_mute_target(store, space, target).await?;
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, FEED_GROUP, MUTES])?;
    let (status, body) = Http::for_session(&session)?
        .authorized_status(&session, (Method::POST, &path), Some(&payload), None)
        .await?;
    let verb = if status == StatusCode::OK {
        "Already muted"
    } else {
        "Muted"
    };
    Ok(Outcome::sentence(body, format!("{verb} {label}.")))
}

async fn remove_mute(store: &Store, mute: &str) -> Result<Outcome> {
    let session = addressing::resolve_sign_in_for_surface(store, FEED_GROUP, MUTES_SURFACE).await?;
    let path = api_path(&[
        NAMESPACES,
        &session.sign_in.namespace,
        FEED_GROUP,
        MUTES,
        mute,
    ])?;
    let body = Http::for_session(&session)?
        .authorized(&session, Method::DELETE, &path, None)
        .await?;
    Ok(Outcome::sentence(body, "Unmuted."))
}

async fn resolve_mute_target(
    store: &Store,
    space: Option<&str>,
    target: &str,
) -> Result<(Session, Value, String)> {
    if let Some(space_input) = space {
        let resolved = Space::resolve(store, space_input, FEED_GROUP).await?;
        if !resolved.session.sign_in.lists(MUTES_SURFACE) {
            return Err(unsupported(&[FEED_GROUP.to_owned()]));
        }
        if let Some(key) = canonical_key(target, 'G') {
            let (goal_id, label) = lookup_goal(&resolved, &key).await?;
            return Ok((resolved.session, json!({"goal": goal_id}), label));
        }
        let agents = load_space_agents(&resolved.session, resolved.reference()).await?;
        if Uuid::parse_str(target).is_ok() {
            if let Some(agent) = agents.into_iter().find(|agent| agent.id == target) {
                return Ok((resolved.session, json!({"agent": agent.id}), agent.name));
            }
            let (goal_id, label) = lookup_goal(&resolved, target).await?;
            return Ok((resolved.session, json!({"goal": goal_id}), label));
        }
        let agent = pick_agent_by_name(&agents, target, Some(&resolved.slug))?;
        return Ok((resolved.session, json!({"agent": agent.id}), agent.name));
    }

    let session = addressing::resolve_sign_in_for_surface(store, FEED_GROUP, MUTES_SURFACE).await?;
    if let Some(key) = canonical_key(target, 'G') {
        let kept = Space::of_record(store, None, &key, FEED_GROUP).await?;
        if !kept.session.sign_in.lists(MUTES_SURFACE) {
            return Err(unsupported(&[FEED_GROUP.to_owned()]));
        }
        let (goal_id, label) = lookup_goal(&kept, &key).await?;
        return Ok((kept.session, json!({"goal": goal_id}), label));
    }
    if Uuid::parse_str(target).is_ok() {
        return Ok((session, json!({"agent": target}), target.to_owned()));
    }
    let agents = load_all_member_agents(&session).await?;
    let agent = pick_agent_by_name(&agents, target, None)?;
    Ok((session, json!({"agent": agent.id}), agent.name))
}

async fn lookup_goal(space: &Space, goal: &str) -> Result<(String, String)> {
    let path = space.path(&["goals", goal])?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    let id = required_text(&body, "id")?.to_owned();
    Ok((id, format_goal_label(&body)))
}

fn format_goal_label(goal: &Value) -> String {
    let key = display_value(&goal["key"]);
    let title = display_value(&goal["title"]);
    if title.is_empty() {
        key
    } else if key.is_empty() {
        title
    } else {
        format!("{key} · {title}")
    }
}

#[derive(Clone, Debug)]
struct AgentTarget {
    id: String,
    name: String,
}

async fn load_all_member_agents(session: &Session) -> Result<Vec<AgentTarget>> {
    let spaces_path = api_path(&[NAMESPACES, &session.sign_in.namespace, SPACES])?;
    let mut space_ids = Vec::new();
    collect_pages(session, &spaces_path, &[], |body| {
        for item in body["items"].as_array().into_iter().flatten() {
            if item["role"].is_string()
                && let Some(id) = item["id"].as_str()
            {
                space_ids.push(id.to_owned());
            }
        }
    })
    .await?;

    let mut by_id = BTreeMap::new();
    for space_id in space_ids {
        for agent in load_space_agents(session, &space_id).await? {
            by_id.entry(agent.id.clone()).or_insert(agent);
        }
    }
    Ok(by_id.into_values().collect())
}

async fn load_space_agents(session: &Session, space_ref: &str) -> Result<Vec<AgentTarget>> {
    let path = api_path(&[
        NAMESPACES,
        &session.sign_in.namespace,
        SPACES,
        space_ref,
        "members",
    ])?;
    let mut by_id = BTreeMap::new();
    for query in [
        [("kind", "agent")].as_slice(),
        &[("kind", "agent"), ("former", "true")],
    ] {
        collect_pages(session, &path, query, |body| {
            collect_agent_targets(body, &mut by_id);
        })
        .await?;
    }
    Ok(by_id.into_values().collect())
}

fn collect_agent_targets(body: &Value, by_id: &mut BTreeMap<String, AgentTarget>) {
    for entry in body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group["agents"].as_array().into_iter().flatten())
    {
        let agent = &entry["agent"];
        if let (Some(id), Some(name)) = (agent["id"].as_str(), agent["name"].as_str()) {
            by_id.entry(id.to_owned()).or_insert_with(|| AgentTarget {
                id: id.to_owned(),
                name: name.to_owned(),
            });
        }
    }
}

async fn collect_pages(
    session: &Session,
    path: &str,
    base_query: &[(&str, &str)],
    mut visit: impl FnMut(&Value),
) -> Result<()> {
    let http = Http::for_session(session)?;
    let mut cursor: Option<String> = None;
    loop {
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (name, value) in base_query {
            query.append_pair(name, value);
        }
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let encoded = query.finish();
        let url = if encoded.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{encoded}")
        };
        let body = http.authorized(session, Method::GET, &url, None).await?;
        visit(&body);
        cursor = body["next_cursor"]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if cursor.is_none() {
            return Ok(());
        }
    }
}

fn pick_agent_by_name(
    agents: &[AgentTarget],
    target: &str,
    space: Option<&str>,
) -> Result<AgentTarget> {
    let exact: Vec<_> = agents.iter().filter(|agent| agent.name == target).collect();
    let matches = if exact.is_empty() {
        let folded = target.to_lowercase();
        agents
            .iter()
            .filter(|agent| agent.name.to_lowercase() == folded)
            .collect()
    } else {
        exact
    };
    match matches.as_slice() {
        [agent] => Ok((*agent).clone()),
        [] => Err(Failure::not_found()),
        _ => {
            let detail = match space {
                Some(space) => format!(
                    "More than one agent in {space} is called '{target}'. Pass the agent ID."
                ),
                None => format!(
                    "More than one agent is called '{target}'. Pass --space or the agent ID."
                ),
            };
            Err(Failure::local(CLI_USAGE, detail))
        }
    }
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
    if options.include_muted {
        query.append_pair("include_muted", "true");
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
    let notice = output::extract_notice(body);
    if items.is_empty() {
        let mut outcome = Outcome::list(Vec::new(), Lines(vec![empty(options, &name, label)]));
        outcome.notice = notice;
        return Ok(outcome);
    }
    let since = label.map_or_else(String::new, |label| format!(" since {label}"));
    let mut outcome = Outcome::list(items.clone(), Lines(card_lines(items, space)))
        .with_human_header(format!("What changed in {name}{since}, newest first"));
    outcome.notice = notice;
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
    if options.include_muted {
        command.push_str(" --include-muted");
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

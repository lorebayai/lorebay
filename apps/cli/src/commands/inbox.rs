use reqwest::Method;
use serde_json::Value;
use url::form_urlencoded;

use crate::addressing;
use crate::agent_shell;
use crate::args::{InboxCommand, Page};
use crate::constants::{CALLER_PERSON_ONLY, INBOX_GROUP, INBOX_SURFACE, NAMESPACES};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome};

use super::search::Lines;
use super::{api_path, display_time, display_value, shown_of_total};

pub(super) async fn run(command: InboxCommand, store: &Store) -> Result<Outcome> {
    let session =
        addressing::resolve_sign_in_for_surface(store, INBOX_GROUP, INBOX_SURFACE).await?;
    if let Some(agent) = &store.agent {
        let sponsor = agent_shell::read_names(store, agent).await?.sponsor_name;
        return Err(Failure::local(
            CALLER_PERSON_ONLY,
            format!(
                "lorebay inbox runs only as a person. Ask {sponsor} to run it from their own CLI sign-in."
            ),
        ));
    }
    match command {
        InboxCommand::List { page } => list(&session, &page).await,
        InboxCommand::Show { update } => show(&session, &update).await,
    }
}

// The Inbox CLI contract fixes each part at 50 updates.
const PAGE_LIMIT: &str = "50";

async fn list(session: &Session, page: &Page) -> Result<Outcome> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, INBOX_GROUP])?;
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("limit", PAGE_LIMIT);
    if let Some(after) = &page.after {
        query.append_pair("after", after);
    }
    let body = Http::for_session(session)?
        .authorized(
            session,
            Method::GET,
            &format!("{path}?{}", query.finish()),
            None,
        )
        .await?;
    let items = body["items"].as_array().ok_or_else(invalid_response)?;
    let total = body["total"].as_u64().ok_or_else(invalid_response)?;
    let namespace = display_value(&body["namespace"]["name"]);
    let notice = output::extract_notice(&body);
    if total == 0 {
        let mut outcome = Outcome::list(
            items.clone(),
            Lines(vec![format!("Nothing in your Inbox in {namespace} yet.")]),
        );
        outcome.notice = notice;
        return Ok(outcome);
    }
    let mut outcome = Outcome::list(
        items.clone(),
        Lines(items.iter().map(update_line).collect()),
    )
    .with_human_header(format!(
        "Your Inbox in {namespace}, newest first. Requests are in lorebay request list."
    ));
    outcome.notice = notice;
    if !body["next_cursor"].is_null() {
        let last = items
            .last()
            .and_then(|item| item["id"].as_str())
            .ok_or_else(invalid_response)?;
        outcome.next = Some(format!(
            "lorebay inbox list --namespace {} --after {}",
            output::shell_word(&session.sign_in.slug),
            output::shell_word(last)
        ));
        outcome = outcome.with_human_footer(shown_of_total(None, items.len(), total));
    }
    Ok(outcome)
}

async fn show(session: &Session, update: &str) -> Result<Outcome> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, INBOX_GROUP, update])?;
    let body = Http::for_session(session)?
        .authorized(session, Method::GET, &path, None)
        .await?;
    let records = body["records"].as_array().ok_or_else(invalid_response)?;
    let mut lines = vec![update_line(&body)];
    for record in records {
        lines.push(
            ["key", "title", "state", "short_link"]
                .into_iter()
                .map(|key| display_value(&record[key]))
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        );
        if let Some(command) = record["read_command"].as_str() {
            lines.push(format!("Read it: {command}"));
        }
    }
    if let Some(command) = body["not_me_command"].as_str() {
        lines.push(format!("Not me: {command}"));
    }
    if let (Some(label), Some(url)) = (
        body["action"]["label"].as_str(),
        body["action"]["url"].as_str(),
    ) {
        lines.push(format!("{label}: {url}"));
    }
    Ok(Outcome::list(vec![body], Lines(lines)))
}

fn update_line(item: &Value) -> String {
    let text = display_value(&item["text"])
        .lines()
        .collect::<Vec<_>>()
        .join(" · ");
    [
        display_value(&item["id"]),
        display_value(&item["label"]),
        text,
        display_value(&item["space"]["name"]),
        display_time(&item["occurred_at"]),
        display_value(&item["short_link"]),
    ]
    .into_iter()
    .filter(|value| !value.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

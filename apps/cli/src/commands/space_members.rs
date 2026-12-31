use std::io::{self, IsTerminal, Write};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::{MemberCommand, OutputMode, Role};
use crate::constants::MEMBER_GROUP;
use crate::constants::{
    CLI_ALREADY_MEMBER, CLI_CONNECTION, NOT_FOUND_EXIT, NOT_FOUND_GENERIC, VALIDATION_FAILED,
};
use crate::credentials::Store;
use crate::error::Failure;
use crate::error::Result;
use crate::http::{Http, required_text};
use crate::output;
use crate::output::{Outcome, Table};
use crate::writes::WriteKey;

use super::context::confirm_or_preview;
use super::person_remove::many;
use super::{Listing, api_path, list_page};

pub(super) async fn run(
    command: MemberCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    match command {
        MemberCommand::Add {
            space,
            username,
            role,
        } => add(store, space.as_deref(), &username, role.map(Role::as_str)).await,
        MemberCommand::List { space, page } => {
            let space = Space::required(store, space.as_deref(), MEMBER_GROUP).await?;
            list_page(
                &space.session,
                page,
                Listing::builder()
                    .path(space.path(&[SPACE_MEMBERS])?)
                    .command(format!("member list --space {}", space.argument()))
                    .columns(vec!["Name", "Username", "Role", "Agents"])
                    .fields(vec!["name", "username", "role", "agents"])
                    .display_field(member_field as fn(&Value, &str) -> String)
                    .build(),
            )
            .await
        }
        MemberCommand::Remove {
            space,
            username,
            yes,
        } => remove(store, space.as_deref(), &username, yes, mode).await,
        MemberCommand::Change {
            space,
            member,
            sponsor: None,
            role: Role::Viewer,
            yes,
        } if store.agent.is_none() => {
            make_viewer(store, space.as_deref(), &member, yes, mode).await
        }
        MemberCommand::Change {
            space,
            member,
            sponsor,
            role,
            ..
        } => {
            set_role(
                store,
                space.as_deref(),
                &member,
                sponsor.as_deref(),
                role.as_str(),
            )
            .await
        }
    }
}

const COLUMNS: [&str; 4] = ["Type", "Username", "Agent name", "Role"];
const FIELDS: [&str; 4] = ["type", "username", "agent_name", "role"];
const SPACE_MEMBERS: &str = "members";

async fn add(
    store: &Store,
    space: Option<&str>,
    username: &str,
    role: Option<&str>,
) -> Result<Outcome> {
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let mut request = json!({"person": username});
    if let Some(role) = role {
        request["role"] = json!(role);
    }
    let path = space.path(&[SPACE_MEMBERS])?;
    let target = (Method::POST, path.as_str());
    let (status, body) = Http::for_session(&space.session)?
        .authorized_status(&space.session, target, Some(&request), None)
        .await?;
    // The server answers 201 for a new member, and 200 for one already in, whom it leaves alone.
    if status != StatusCode::OK {
        return Ok(space_member_output(body));
    }
    let person = body["username"].as_str().unwrap_or(username).to_owned();
    if let Some(asked) = role
        && body["role"] != asked
    {
        return Err(already_member(&space, &person, &body["role"], asked));
    }
    let person = output::safe(&person);
    let note = format!("{person} was already in this space. Nothing changed.");
    Ok(space_member_output(body).with_human_footer(note))
}

fn already_member(space: &Space, person: &str, held: &Value, asked: &str) -> Failure {
    let place = format!("{}/{}", space.session.sign_in.slug, space.slug);
    Failure::local(
        CLI_ALREADY_MEMBER,
        format!(
            "{} is already in {} as {}. To change the role, run lorebay member change {} --role {asked} --space {}.",
            output::safe(person),
            output::safe(&place),
            output::safe(held.as_str().unwrap_or_default()),
            output::shell_word(person),
            space.argument()
        ),
    )
}

async fn remove(
    store: &Store,
    space: Option<&str>,
    username: &str,
    yes: bool,
    mode: OutputMode,
) -> Result<Outcome> {
    api_path(&[username])?;
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    // An agent's call asks its person, so it has no preview to confirm.
    if store.agent.is_some() {
        let path = space.path(&[SPACE_MEMBERS, username])?;
        let body = http
            .authorized(&space.session, Method::DELETE, &path, Some(&json!({})))
            .await?;
        return Ok(Outcome::completion_with_body(body, "Member removed."));
    }
    let (space, path) = pinned_member_path(&http, &space, username).await?;
    let result = http
        .authorized_without_key(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm": false})),
        )
        .await;
    let preview = match result {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Some(body["preview"].clone())
        }
        Err(Failure::Server { body, .. })
            if body["code"] == NOT_FOUND_GENERIC
                && WriteKey::has_pending(&space.session.store, &space.session.sign_in, None)
                    .await? =>
        {
            None
        }
        Err(error) => return Err(error),
        Ok(_) => {
            return Err(Failure::local(
                CLI_CONNECTION,
                "The server did not return a confirmation preview.",
            ));
        }
    };
    if let Some(preview) = preview {
        let target = format!("{username} from {}", space.slug);
        confirm_list(preview, (mode, yes), " leaves", ("Remove", &target))?;
    }
    let body = http
        .authorized(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm": true})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, "Member removed."))
}

pub(super) fn print_preview(preview: &Value, mode: OutputMode, yes: bool) -> Result<()> {
    print_list(preview, (mode, yes), " leaves")
}

/// Prints the list, then asks unless `--yes`; a refusal in JSON carries the list.
pub(super) fn confirm_list(
    preview: Value,
    (mode, yes): (OutputMode, bool),
    agent_verb: &str,
    (action, target): (&str, &str),
) -> Result<()> {
    print_list(&preview, (mode, yes), agent_verb)?;
    confirm_or_preview(action, target, preview, yes, mode)
}

fn print_list(preview: &Value, (mode, yes): (OutputMode, bool), agent_verb: &str) -> Result<()> {
    if matches!(mode, OutputMode::Json) {
        if yes || io::stdin().is_terminal() {
            writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
        }
        return Ok(());
    }
    for item in preview.as_array().into_iter().flatten() {
        let line = if let Some(line) = item.as_str() {
            line.to_owned()
        } else if item["kind"] == "agent" {
            let count = |field: &str| item[field].as_u64().unwrap_or_default();
            format!(
                "Agent {}{agent_verb}: {} released, {} canceled, {} returned, {} withdrawn.",
                item["agent_name"].as_str().unwrap_or_default(),
                many(count("goals_released"), "goal"),
                many(count("tasks_canceled"), "task"),
                many(count("planned_tasks_returned"), "planned task"),
                many(count("requests_withdrawn"), "request"),
            )
        } else if item["kind"] == "goal" {
            format!(
                "Goal {} {} passes to {} (@{}).",
                item["key"].as_str().unwrap_or_default(),
                item["title"].as_str().unwrap_or_default(),
                item["recipient"]["name"].as_str().unwrap_or_default(),
                item["recipient"]["username"].as_str().unwrap_or_default()
            )
        } else if item["kind"] == "requests" {
            format!(
                "{} open request(s) pass to {} (@{}).",
                item["count"],
                item["recipient"]["name"].as_str().unwrap_or_default(),
                item["recipient"]["username"].as_str().unwrap_or_default()
            )
        } else if item["kind"] == "withdrawn_requests" {
            let count = item["count"].as_u64().unwrap_or_default();
            let noun = if count == 1 { "request" } else { "requests" };
            format!("{count} {noun} withdrawn.")
        } else {
            item.to_string()
        };
        output::hint(&line)?;
        if item["kind"] == "agent" {
            print_agent_work(item)?;
        }
    }
    Ok(())
}

fn print_agent_work(item: &Value) -> Result<()> {
    for (field, label) in [
        ("canceled_tasks", "Canceled"),
        ("returned_tasks", "Returned"),
        ("withdrawn_requests", "Withdrawn"),
    ] {
        for work in item[field].as_array().into_iter().flatten() {
            let key = output::safe(work["key"].as_str().unwrap_or_default());
            let title = output::safe(work["title"].as_str().unwrap_or_default());
            let separator = if title.is_empty() { "" } else { " " };
            output::hint(&format!("  {label}: {key}{separator}{title}"))?;
        }
    }
    Ok(())
}

async fn make_viewer(
    store: &Store,
    space: Option<&str>,
    username: &str,
    yes: bool,
    mode: OutputMode,
) -> Result<Outcome> {
    api_path(&[username])?;
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let (space, path) = pinned_member_path(&http, &space, username).await?;
    let role = Role::Viewer.as_str();
    // A server that doesn't know `confirm` refuses it rather than change the role unasked.
    let result = http
        .authorized_without_key(
            &space.session,
            Method::PATCH,
            &path,
            Some(&json!({"role": role, "confirm": false})),
        )
        .await;
    match result {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            let target = format!("{username} a Viewer of {}", space.slug);
            confirm_list(body["preview"].clone(), (mode, yes), "", ("Make", &target))?;
        }
        Err(error) => return Err(error),
        // A key kept from a lost reply is spent now, so it can't answer a later change.
        Ok(member) => {
            if !WriteKey::has_pending(&space.session.store, &space.session.sign_in, None).await? {
                return Ok(space_member_output(member));
            }
        }
    }
    let body = http
        .authorized(
            &space.session,
            Method::PATCH,
            &path,
            Some(&json!({"role": role, "confirm": true})),
        )
        .await?;
    Ok(space_member_output(body))
}

async fn pinned_member_path(http: &Http, space: &Space, username: &str) -> Result<(Space, String)> {
    let space = super::pin_space_for_retry(http, space).await?;
    let member = match member_person_id(http, &space, username).await {
        Ok(id) => id,
        Err(error)
            if error.exit_code() == NOT_FOUND_EXIT
                && WriteKey::has_pending(&space.session.store, &space.session.sign_in, None)
                    .await? =>
        {
            username.to_owned()
        }
        Err(error) => return Err(error),
    };
    let path = space.path(&[SPACE_MEMBERS, &member])?;
    Ok((space, path))
}

async fn member_person_id(http: &Http, space: &Space, username: &str) -> Result<String> {
    if Uuid::parse_str(username).is_ok() {
        return Ok(username.to_owned());
    }
    let base = space.path(&[SPACE_MEMBERS])?;
    let mut cursor: Option<String> = None;
    loop {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("kind", "person");
        query.append_pair("limit", "100");
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let path = format!("{base}?{}", query.finish());
        let page = http
            .authorized(&space.session, Method::GET, &path, None)
            .await?;
        if let Some(id) = page["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["person"]["username"].as_str() == Some(username))
            .and_then(|item| required_text(&item["person"], "id").ok())
        {
            return Ok(id.to_owned());
        }
        cursor = page["next_cursor"]
            .as_str()
            .filter(|cursor| !cursor.is_empty())
            .map(str::to_owned);
        if cursor.is_none() {
            return Err(Failure::not_found());
        }
    }
}

async fn set_role(
    store: &Store,
    space: Option<&str>,
    member: &str,
    sponsor: Option<&str>,
    role: &str,
) -> Result<Outcome> {
    api_path(&[member])?;
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let request = match sponsor {
        Some(sponsor) => json!({"role": role, "sponsor": sponsor}),
        None => json!({"role": role}),
    };
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::PATCH,
            &space.path(&[SPACE_MEMBERS, member])?,
            Some(&request),
        )
        .await?;
    Ok(space_member_output(body))
}

pub(super) fn space_member_output(body: Value) -> Outcome {
    let row = FIELDS
        .iter()
        .map(|field| body[field].as_str().unwrap_or_default().to_owned())
        .collect();
    Outcome::new(
        body,
        Table::builder()
            .columns(COLUMNS.to_vec())
            .rows(vec![row])
            .build(),
    )
}

fn member_field(item: &Value, field: &str) -> String {
    match field {
        "name" | "username" => item["person"][field]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        "agents" => item["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|agent| {
                let state = if agent.get("former").is_some() {
                    "former"
                } else {
                    agent["state"].as_str().unwrap_or_default()
                };
                format!(
                    "{} ({state})",
                    agent["agent"]["name"].as_str().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join(", "),
        "role" => {
            let role = if cap_lowers_role(item) {
                super::spaces::cap_label(&item["space_role_cap"])
                    .unwrap_or_else(|| super::display_field(item, field))
            } else {
                super::display_field(item, field)
            };
            if item["through_reach"] == true {
                format!("{role} · through reach")
            } else {
                role
            }
        }
        _ => item[field].as_str().unwrap_or_default().to_owned(),
    }
}

fn cap_lowers_role(item: &Value) -> bool {
    let order = ["viewer", "contributor", "admin", "owner"];
    let rank = |role: &Value| order.iter().position(|name| role.as_str() == Some(*name));
    rank(&item["space_role_cap"]["role"])
        .zip(rank(&item["role"]))
        .is_some_and(|(cap, own)| cap < own)
}

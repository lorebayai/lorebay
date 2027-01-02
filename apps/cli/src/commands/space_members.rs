use std::io::{self, IsTerminal, Write};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::{MemberCommand, OutputMode, Page, Role};
use crate::constants::{
    CLI_ALREADY_MEMBER, CLI_CANCELLED, CLI_CONNECTION, CLI_USAGE, MEMBER_GROUP,
    REQUEST_PREVIEW_CHANGED, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget};
use crate::error::Failure;
use crate::error::Result;
use crate::http::{Http, invalid_response, required_text};
use crate::output;
use crate::output::{Outcome, Table};
use crate::writes::{WriteKey, bound_elsewhere};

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
        MemberCommand::List { space, page } => list_members(store, space.as_deref(), page).await,
        MemberCommand::Remove {
            space,
            username,
            yes,
            confirmation,
        } => {
            remove(
                store,
                space.as_deref(),
                &username,
                (yes, confirmation),
                mode,
            )
            .await
        }
        MemberCommand::Change {
            space,
            member,
            sponsor: None,
            role: Role::Viewer,
            yes,
            confirmation,
        } if store.agent.is_none() => {
            make_viewer(store, space.as_deref(), &member, (yes, confirmation), mode).await
        }
        MemberCommand::Change {
            space,
            member,
            sponsor,
            role,
            confirmation,
            ..
        } => {
            change_non_viewer_role(
                store,
                (space.as_deref(), &member, sponsor.as_deref()),
                (role, confirmation),
            )
            .await
        }
    }
}

async fn list_members(store: &Store, space: Option<&str>, page: Page) -> Result<Outcome> {
    let space = Space::required(store, space, MEMBER_GROUP).await?;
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

async fn change_non_viewer_role(
    store: &Store,
    (space, member, sponsor): (Option<&str>, &str, Option<&str>),
    (role, confirmation): (Role, Option<String>),
) -> Result<Outcome> {
    if confirmation.is_some() && !matches!(role, Role::Viewer) {
        return Err(Failure::local(
            CLI_USAGE,
            "--confirmation applies only when making a member a Viewer.",
        ));
    }
    set_role(store, space, member, sponsor, (role.as_str(), confirmation)).await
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
    (yes, confirmation): (bool, Option<String>),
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
    let view = PreviewRender {
        mode,
        agent_verb: " leaves",
        render: render_member_preview,
    };
    if let Some(body) =
        replay_saved_confirmation(&space.session, Method::DELETE, &json!({}), view).await?
    {
        return Ok(Outcome::completion_with_body(body, "Member removed."));
    }
    let (space, path, member_id) = pinned_member_path(&http, &space, username).await?;
    let target_label = format!("{username} from {}", space.slug);
    let body = confirmed_write(
        ConfirmTarget {
            session: &space.session,
            method: Method::DELETE,
            path: &path,
            id: member_id,
            base_body: json!({}),
            confirmation,
        },
        ConfirmPrompt {
            action: "Remove",
            target: &target_label,
            yes,
            require_preview: false,
            view,
        },
    )
    .await?;
    Ok(Outcome::completion_with_body(body, "Member removed."))
}

#[derive(Clone, Copy)]
pub(super) struct PreviewRender {
    pub mode: OutputMode,
    pub agent_verb: &'static str,
    pub render: fn(&Value, OutputMode, &str) -> Result<()>,
}

#[derive(Clone, Copy)]
pub(super) struct ConfirmPrompt<'a> {
    pub action: &'a str,
    pub target: &'a str,
    pub yes: bool,
    pub require_preview: bool,
    pub view: PreviewRender,
}

pub(super) struct ConfirmTarget<'a> {
    pub session: &'a Session,
    pub method: Method,
    pub path: &'a str,
    pub id: Uuid,
    pub base_body: Value,
    pub confirmation: Option<String>,
}

pub(super) enum PreviewStep {
    Done(Value),
    NeedsConfirm(Value, String),
}

pub(super) async fn replay_saved_confirmation(
    session: &Session,
    method: Method,
    base_body: &Value,
    view: PreviewRender,
) -> Result<Option<Value>> {
    let Some((write, target)) =
        WriteKey::saved_with_target(&session.store, &session.sign_in, None).await?
    else {
        return Ok(None);
    };
    let path = target.path.as_deref().ok_or_else(invalid_response)?;
    let body = confirmed_body(base_body, target.confirmation.as_deref());
    let result = Http::for_session(session)?
        .authorized_keyed(session, (method, path), Some(&body), &write)
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(&session.store, exit).await?;
    hint_preview_changed(&result, view)?;
    result.map(Some)
}

pub(super) async fn confirmed_write(
    target: ConfirmTarget<'_>,
    prompt: ConfirmPrompt<'_>,
) -> Result<Value> {
    if let Some(token) = target.confirmation.as_deref() {
        return send_explicit_confirmation(&target, token, prompt.view).await;
    }
    let (preview, confirmation) = match fetch_preview(&target).await? {
        PreviewStep::Done(_) if prompt.require_preview => {
            return Err(Failure::local(
                CLI_CONNECTION,
                "The server did not return a confirmation preview.",
            ));
        }
        PreviewStep::Done(body) => return Ok(body),
        PreviewStep::NeedsConfirm(preview, confirmation) => (preview, confirmation),
    };
    if prompt.yes || !io::stdin().is_terminal() {
        if !matches!(prompt.view.mode, OutputMode::Json) {
            (prompt.view.render)(&preview, prompt.view.mode, prompt.view.agent_verb)?;
        }
        return Err(Failure::local(
            CLI_CANCELLED,
            format!("Confirm with --confirmation {confirmation}"),
        )
        .local_with_confirmation(preview, confirmation));
    }
    interactive_confirm_loop(&target, prompt, preview, confirmation).await
}

async fn send_explicit_confirmation(
    target: &ConfirmTarget<'_>,
    token: &str,
    view: PreviewRender,
) -> Result<Value> {
    let write = WriteKey::begin_with_target(&target.session.store, &target.session.sign_in).await?;
    let bound = bind_confirmation_target(&write, target, token).await?;
    let body = confirmed_body(&target.base_body, bound.confirmation.as_deref());
    let result = Http::for_session(target.session)?
        .authorized_keyed(
            target.session,
            (target.method.clone(), target.path),
            Some(&body),
            &write,
        )
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(&target.session.store, exit).await?;
    hint_preview_changed(&result, view)?;
    result
}

pub(super) fn hint_preview_changed(result: &Result<Value>, view: PreviewRender) -> Result<()> {
    if let Err(Failure::Server { body, .. }) = result
        && body["code"] == REQUEST_PREVIEW_CHANGED
        && !matches!(view.mode, OutputMode::Json)
    {
        output::hint("This changed since you read it.")?;
        (view.render)(&body["preview"], view.mode, view.agent_verb)?;
        if let Some(new_val) = body["confirmation"].as_str() {
            output::hint(&format!("Confirm with --confirmation {new_val}"))?;
        }
    }
    Ok(())
}

pub(super) async fn fetch_preview(target: &ConfirmTarget<'_>) -> Result<PreviewStep> {
    let mut body = target.base_body.clone();
    body["confirm"] = json!(false);
    let response = Http::for_session(target.session)?
        .authorized_without_key(
            target.session,
            target.method.clone(),
            target.path,
            Some(&body),
        )
        .await;
    match response {
        Ok(body) => Ok(PreviewStep::Done(body)),
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            let confirmation = body["confirmation"]
                .as_str()
                .ok_or_else(invalid_response)?
                .to_owned();
            Ok(PreviewStep::NeedsConfirm(
                body["preview"].clone(),
                confirmation,
            ))
        }
        Err(error) => Err(error),
    }
}

async fn interactive_confirm_loop(
    target: &ConfirmTarget<'_>,
    prompt: ConfirmPrompt<'_>,
    mut preview: Value,
    mut confirmation: String,
) -> Result<Value> {
    let http = Http::for_session(target.session)?;
    let mut write: Option<WriteKey> = None;
    loop {
        show_interactive_preview(&preview, &confirmation, prompt.view)?;
        if let Err(error) = output::confirm(prompt.action, prompt.target) {
            if let Some(key) = write.take() {
                key.finish(&target.session.store, error.exit_code()).await?;
            }
            return Err(if matches!(prompt.view.mode, OutputMode::Json) {
                error.local_with_confirmation(preview, confirmation)
            } else {
                error
            });
        }
        let key = ensure_confirmation_key(&mut write, target, &confirmation).await?;
        let body = confirmed_body(&target.base_body, Some(&confirmation));
        match http
            .authorized_keyed(
                target.session,
                (target.method.clone(), target.path),
                Some(&body),
                key,
            )
            .await
        {
            Ok(body) => {
                if let Some(key) = write.take() {
                    key.finish(&target.session.store, 0).await?;
                }
                return Ok(body);
            }
            Err(Failure::Server { ref body, .. })
                if body["code"] == REQUEST_PREVIEW_CHANGED
                    && body["preview"].is_array()
                    && body["confirmation"].is_string() =>
            {
                if !matches!(prompt.view.mode, OutputMode::Json) {
                    output::hint("This changed since you read it.")?;
                }
                preview = body["preview"].clone();
                confirmation = body["confirmation"].as_str().unwrap_or_default().to_owned();
            }
            Err(error) => {
                if let Some(key) = write.take() {
                    key.finish(&target.session.store, error.exit_code()).await?;
                }
                return Err(error);
            }
        }
    }
}

pub(super) fn show_interactive_preview(
    preview: &Value,
    confirmation: &str,
    view: PreviewRender,
) -> Result<()> {
    if matches!(view.mode, OutputMode::Json) {
        if io::stdin().is_terminal() {
            writeln!(
                io::stderr().lock(),
                "{}",
                json!({"preview": preview, "confirmation": confirmation})
            )?;
        }
        return Ok(());
    }
    (view.render)(preview, view.mode, view.agent_verb)
}

async fn ensure_confirmation_key<'a>(
    slot: &'a mut Option<WriteKey>,
    target: &ConfirmTarget<'_>,
    confirmation: &str,
) -> Result<&'a WriteKey> {
    if let Some(key) = slot.as_ref() {
        key.update_target_confirmation(&target.session.store, confirmation.to_owned())
            .await?;
    } else {
        let key =
            WriteKey::begin_with_target(&target.session.store, &target.session.sign_in).await?;
        bind_confirmation_target(&key, target, confirmation).await?;
        *slot = Some(key);
    }
    slot.as_ref().ok_or_else(invalid_response)
}

async fn bind_confirmation_target(
    write: &WriteKey,
    target: &ConfirmTarget<'_>,
    confirmation: &str,
) -> Result<WriteTarget> {
    let observed = WriteTarget::builder()
        .id(target.id)
        .path(Some(target.path.to_owned()))
        .confirmation(Some(confirmation.to_owned()))
        .build();
    let bound = write.bind_target(&target.session.store, observed).await?;
    if bound.id != target.id || bound.path.as_deref() != Some(target.path) {
        return Err(bound_elsewhere());
    }
    Ok(bound)
}

fn confirmed_body(base: &Value, confirmation: Option<&str>) -> Value {
    let mut body = base.clone();
    body["confirm"] = json!(true);
    if let Some(confirmation) = confirmation {
        body["confirmation"] = json!(confirmation);
    }
    body
}

pub(super) fn render_member_preview(
    preview: &Value,
    mode: OutputMode,
    agent_verb: &str,
) -> Result<()> {
    print_list(preview, (mode, false), agent_verb)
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
    (yes, confirmation): (bool, Option<String>),
    mode: OutputMode,
) -> Result<Outcome> {
    api_path(&[username])?;
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let role = Role::Viewer.as_str();
    let base_body = json!({"role": role});
    let view = PreviewRender {
        mode,
        agent_verb: "",
        render: render_member_preview,
    };
    if let Some(body) =
        replay_saved_confirmation(&space.session, Method::PATCH, &base_body, view).await?
    {
        return Ok(space_member_output(body));
    }
    let http = Http::for_session(&space.session)?;
    let (space, path, member_id) = pinned_member_path(&http, &space, username).await?;
    let target_label = format!("{username} a Viewer of {}", space.slug);
    let body = confirmed_write(
        ConfirmTarget {
            session: &space.session,
            method: Method::PATCH,
            path: &path,
            id: member_id,
            base_body,
            confirmation,
        },
        ConfirmPrompt {
            action: "Make",
            target: &target_label,
            yes,
            require_preview: false,
            view,
        },
    )
    .await?;
    Ok(space_member_output(body))
}

async fn pinned_member_path(
    http: &Http,
    space: &Space,
    username: &str,
) -> Result<(Space, String, Uuid)> {
    let space = super::pin_space_for_retry(http, space).await?;
    let member = member_person_id(http, &space, username).await?;
    let member_id = Uuid::parse_str(&member).map_err(|_| invalid_response())?;
    let path = space.path(&[SPACE_MEMBERS, &member])?;
    Ok((space, path, member_id))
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
    (role, confirmation): (&str, Option<String>),
) -> Result<Outcome> {
    api_path(&[member])?;
    let space = Space::required(store, space, MEMBER_GROUP).await?;
    let mut request = match sponsor {
        Some(sponsor) => json!({"role": role, "sponsor": sponsor}),
        None => json!({"role": role}),
    };
    if let Some(confirmation) = confirmation {
        request["confirm"] = json!(true);
        request["confirmation"] = json!(confirmation);
    }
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

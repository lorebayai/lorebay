use std::io::{self, IsTerminal, Write};
use std::iter::once;
use std::slice;

use chrono::{DateTime, Local};
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::{self, Space};
use crate::args::{
    AddedRole, JOIN_PROMPT_TOOLS, JoiningRole, OutputMode, Page, SpaceAdders, SpaceCommand,
    SpaceView, SpaceVisibility,
};
use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, CODE, NAMESPACES, NOT_FOUND_GENERIC, SPACE_GROUP, SPACES,
    VALIDATION_FAILED,
};
use crate::credentials::{CachedSpace, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Field, Fields, Outcome, confirm, shell_word};
use crate::writes::WriteKey;

use super::space_members::{print_preview, space_member_output};
use super::{Listing, api_path, page_outcome, read_page};

pub(super) async fn run(command: SpaceCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        SpaceCommand::Archive { space, yes } => archive(store, &space, yes, mode).await,
        SpaceCommand::Delete { space, name, yes } => delete(store, &space, name, yes, mode).await,
        SpaceCommand::Restore { space } => restore(store, &space).await,
        SpaceCommand::Change {
            space,
            name,
            about,
            agent_ok,
            agent_role,
            visibility,
            joining_role,
            adders,
        } => {
            change(
                store,
                &space,
                space_request(
                    name,
                    about,
                    (agent_ok, agent_role),
                    (visibility, joining_role, adders),
                ),
            )
            .await
        }
        SpaceCommand::Create {
            name,
            slug,
            agent_ok,
            agent_role,
            visibility,
        } => {
            let request = new_space(name, slug, (agent_ok, agent_role), visibility);
            create(store, request).await
        }
        SpaceCommand::Join { space } => join(store, &space).await,
        SpaceCommand::JoinAsOwner { space, yes } => join_as_owner(store, &space, yes, mode).await,
        SpaceCommand::JoinPrompt {
            space,
            tool,
            prompt_only,
        } => join_prompt(store, &space, tool, prompt_only).await,
        SpaceCommand::Leave {
            space,
            goals,
            requests,
            yes,
        } => leave(store, &space, (goals, requests), (yes, mode)).await,
        SpaceCommand::List {
            page,
            view,
            visibility,
        } => list(store, page, view, visibility).await,
        SpaceCommand::RotateJoinCode { space } => rotate_prompt(store, &space).await,
        SpaceCommand::Show { space } => show(store, &space).await,
        SpaceCommand::Use { space } => super::space_use::run(store, &space).await,
    }
}

pub(super) async fn read(space: &Space, member_only: bool) -> Result<Outcome> {
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    if let Some(command) = outside_join_command(&body) {
        return if member_only {
            Err(Failure::not_found())
        } else {
            Ok(outside_space_output(
                body,
                &space.session.sign_in.slug,
                command,
            ))
        };
    }
    let cached = require_member_space(&body)?;
    space
        .session
        .store
        .cache_spaces(space.session.sign_in.id, &[cached])
        .await?;
    Ok(space_output(body))
}

pub(super) async fn space_name(space: &Space) -> String {
    let store = &space.session.store;
    let id = space.session.sign_in.id;
    if let Ok(Some(cached)) = store.cached_space(id, space.reference())
        && let Some(name) = cached.space_name
    {
        return name;
    }
    let Some(body) = best_effort_get(space, space.path(&[])).await else {
        return space.slug.clone();
    };
    // A space read without a role in it has a name too, and is not saved as the reader's.
    let Some(cached) = cached_space_from_value(&body) else {
        let name = body["name"].as_str().map(str::to_owned);
        return name.unwrap_or_else(|| space.slug.clone());
    };
    let _ = store.cache_spaces(id, slice::from_ref(&cached)).await;
    cached.space_name.unwrap_or_else(|| space.slug.clone())
}

pub(super) async fn best_effort_get(space: &Space, path: Result<String>) -> Option<Value> {
    Http::for_session(&space.session)
        .ok()?
        .authorized(&space.session, Method::GET, &path.ok()?, None)
        .await
        .ok()
}

pub(super) fn cached_space_from_value(body: &Value) -> Option<CachedSpace> {
    match body["role"].as_str()? {
        "admin" | "contributor" | "owner" | "viewer" => {}
        _ => return None,
    }
    let space_slug = body["slug"].as_str()?.to_owned();
    let namespace_id = Uuid::parse_str(body["namespace"]["id"].as_str()?).ok()?;
    let space_id = Uuid::parse_str(body["id"].as_str()?).ok()?;
    let space_name = body["name"].as_str().map(str::to_owned);
    Some(
        CachedSpace::builder()
            .space_slug(space_slug)
            .namespace_id(namespace_id)
            .space_id(space_id)
            .space_name(space_name)
            .build(),
    )
}

pub(super) fn require_member_space(body: &Value) -> Result<CachedSpace> {
    cached_space_from_value(body).ok_or_else(|| {
        if outside_join_command(body).is_some() {
            Failure::not_found()
        } else {
            invalid_response()
        }
    })
}

async fn cache_space_value(store: &Store, sign_in_id: Uuid, body: &Value) -> Result<()> {
    if let Some(cached) = cached_space_from_value(body) {
        store.cache_spaces(sign_in_id, &[cached]).await?;
    }
    Ok(())
}

async fn list(
    store: &Store,
    page: Page,
    view: SpaceView,
    visibility: Option<SpaceVisibility>,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, SPACE_GROUP).await?;
    let namespace = &session.sign_in.namespace;
    let mut command = format!(
        "space list --namespace {}",
        shell_word(&session.sign_in.slug)
    );
    let mut columns = vec![
        "Slug",
        "Name",
        "About",
        "Role",
        "Visibility",
        "People",
        "Agents",
    ];
    let mut fields = vec![
        "slug",
        "name",
        "about",
        "role",
        "visibility",
        "people",
        "agents",
    ];
    let mut query = Vec::new();
    if matches!(view, SpaceView::Archived) {
        command.push_str(" --view archived");
        query.push(("view", "archived".to_owned()));
        columns.push("Status");
        fields.push("archive_mark");
    }
    if let Some(visibility) = visibility {
        let value = visibility.as_str();
        command.push_str(&format!(" --visibility {value}"));
        query.push(("visibility", value.to_owned()));
    }
    columns.push("ID");
    fields.push("id");
    let listing = Listing::builder()
        .path(api_path(&[NAMESPACES, namespace, SPACES])?)
        .command(command)
        .columns(columns)
        .fields(fields)
        .query(query)
        .display_field(space_list_field as fn(&Value, &str) -> String)
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let items: Vec<_> = body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(cached_space_from_value)
        .collect();
    session
        .store
        .cache_spaces(session.sign_in.id, &items)
        .await?;
    page_outcome(&listing, &body)
}

fn space_list_field(item: &Value, field: &str) -> String {
    match field {
        "archive_mark" => archive_mark(item).unwrap_or_default(),
        "visibility" => visibility_label(item).unwrap_or_default().to_owned(),
        "people" | "agents" => super::display_field(&item["counts"], field),
        _ => super::display_field(item, field),
    }
}

async fn join(store: &Store, target: &str) -> Result<Outcome> {
    let space = Space::resolve(store, target, SPACE_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&["join"])?,
            Some(&json!({})),
        )
        .await?;
    Ok(space_member_output(body))
}

async fn join_as_owner(store: &Store, space: &str, yes: bool, mode: OutputMode) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let (space, _) = super::pin_target(&http, &space, None).await?;
    let path = space.path(&["join-as-owner"])?;
    let preview = match http
        .authorized_without_key(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"confirm": false})),
        )
        .await
    {
        Ok(body) => {
            let record = http
                .authorized(&space.session, Method::GET, &space.path(&[])?, None)
                .await?;
            let name = record["name"].as_str().unwrap_or(&space.slug);
            return Ok(Outcome::sentence(
                body,
                format!("You're already an Owner of {name}."),
            ));
        }
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            body["preview"].clone()
        }
        Err(error) => return Err(error),
    };
    print_preview(&preview, mode, yes)?;
    if !yes {
        output::confirm("Join as an Owner of", &space.slug).map_err(|error| {
            if matches!(mode, OutputMode::Json) {
                error.local_with_preview(preview)
            } else {
                error
            }
        })?;
    }
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"confirm": true})),
        )
        .await?;
    Ok(Outcome::completion_with_body(
        body,
        "Joined as an Owner through reach.",
    ))
}

async fn leave(
    store: &Store,
    space: &str,
    (goals, requests): (Vec<String>, Option<String>),
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let goals = parse_goal_recipients(&goals)?;
    let space = Space::resolve(store, space, SPACE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let mut body = json!({});
    if !goals.is_empty() {
        body["goals"] = json!(goals);
    }
    if let Some(requests) = &requests {
        body["requests"] = json!(requests);
    }
    // An agent's call raises an Approval for its person, so it sends no confirm and has no preview.
    if store.agent.is_some() {
        let path = space.path(&["leave"])?;
        let answer = http
            .authorized(&space.session, Method::POST, &path, Some(&body))
            .await?;
        return Ok(Outcome::completion_with_body(answer, "Left the space."));
    }
    let space = super::pin_space_for_retry(&http, &space).await?;
    let path = space.path(&["leave"])?;
    body["confirm"] = json!(false);
    let preview = preview_leave(&http, &space, &path, &body).await?;
    if let Some(preview) = preview {
        super::space_members::confirm_list(
            preview,
            (mode, yes),
            " leaves",
            ("Leave", &space.slug),
        )?;
    }
    body["confirm"] = json!(true);
    let answer = http
        .authorized(&space.session, Method::POST, &path, Some(&body))
        .await?;
    Ok(Outcome::completion_with_body(answer, "Left the space."))
}

async fn preview_leave(
    http: &Http,
    space: &Space,
    path: &str,
    body: &Value,
) -> Result<Option<Value>> {
    match http
        .authorized_without_key(&space.session, Method::POST, path, Some(body))
        .await
    {
        Ok(_) => Err(Failure::local(
            CLI_CONNECTION,
            "The server did not return a confirmation preview.",
        )),
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(Some(body["preview"].clone()))
        }
        Err(Failure::Server { body, .. })
            if body["code"] == NOT_FOUND_GENERIC
                && WriteKey::has_pending(&space.session.store, &space.session.sign_in, None)
                    .await? =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn parse_goal_recipients(entries: &[String]) -> Result<serde_json::Map<String, Value>> {
    let mut map = serde_json::Map::new();
    for entry in entries {
        let Some((goal, person)) = entry.split_once('=') else {
            return Err(Failure::local(
                VALIDATION_FAILED,
                "--goal must be GOAL=PERSON (for example G-1=alex).",
            ));
        };
        let (goal, person) = (goal.trim(), person.trim());
        if goal.is_empty() || person.is_empty() {
            return Err(Failure::local(
                VALIDATION_FAILED,
                "--goal must be GOAL=PERSON (for example G-1=alex).",
            ));
        }
        map.insert(goal.to_owned(), Value::String(person.to_owned()));
    }
    Ok(map)
}

async fn change(store: &Store, space: &str, request: Value) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::PATCH,
            &space.path(&[])?,
            Some(&request),
        )
        .await?;
    cache_space_value(&space.session.store, space.session.sign_in.id, &body).await?;
    Ok(space_output(body))
}

async fn create(store: &Store, request: Value) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, SPACE_GROUP).await?;
    let namespace = &session.sign_in.namespace;
    let body = Http::for_session(&session)?
        .authorized(
            &session,
            Method::POST,
            &api_path(&[NAMESPACES, namespace, SPACES])?,
            Some(&request),
        )
        .await
        .map_err(name_free_slug)?;
    cache_space_value(&session.store, session.sign_in.id, &body).await?;
    Ok(space_output(body).with_human_notice())
}

// A taken slug's refusal names its suggestion itself; a missing one's doesn't.
fn name_free_slug(failure: Failure) -> Failure {
    let body = failure.body();
    match body["suggestion"].as_str() {
        Some(slug) if body[CODE] == VALIDATION_FAILED => {
            failure.context(&format!("Add --slug {slug}."))
        }
        _ => failure,
    }
}

fn new_space(
    name: String,
    slug: Option<String>,
    agents: (Option<bool>, Option<AddedRole>),
    visibility: Option<SpaceVisibility>,
) -> Value {
    let mut request = space_request(Some(name), None, agents, (visibility, None, None));
    if let Some(slug) = slug {
        request["slug"] = json!(slug);
    }
    request
}

fn space_request(
    name: Option<String>,
    about: Option<String>,
    (agent_ok, agent_role): (Option<bool>, Option<AddedRole>),
    (visibility, joining_role, adders): (
        Option<SpaceVisibility>,
        Option<JoiningRole>,
        Option<SpaceAdders>,
    ),
) -> Value {
    let mut request = json!({});
    if let Some(name) = name {
        request["name"] = json!(name);
    }
    if let Some(about) = about {
        request["about"] = if about.is_empty() {
            Value::Null
        } else {
            Value::String(about)
        };
    }
    if let Some(approval) = agent_ok {
        request["agent_ok"] = json!(approval);
    }
    if let Some(role) = agent_role {
        request["agent_role"] = json!(role.as_str());
    }
    if let Some(visibility) = visibility {
        request["visibility"] = json!(visibility.as_str());
    }
    if let Some(role) = joining_role {
        request["joining_role"] = json!(role.as_str());
    }
    if let Some(adders) = adders {
        request["adders"] = json!(adders.as_str());
    }
    request
}

async fn rotate_prompt(store: &Store, space: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP).await?;
    let method = Method::POST;
    let path = space.path(&["rotate-join-code"])?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, method, &path, None)
        .await?;
    let fields = Fields::builder()
        .values(vec![Field::Multiline(
            "Prompt",
            body["prompt"].as_str().unwrap_or_default().into(),
        )])
        .build();
    Ok(Outcome::new(body, fields))
}

async fn show(store: &Store, space: &str) -> Result<Outcome> {
    read(&Space::resolve(store, space, SPACE_GROUP).await?, false).await
}

fn visibility_label(body: &Value) -> Option<&'static str> {
    match body["visibility"].as_str()? {
        "open" => Some("Open"),
        "private" => Some("Private"),
        _ => None,
    }
}

fn outside_join_command(body: &Value) -> Option<&'static str> {
    if body.get("role").is_some() || body.get("caller_person").is_some() {
        return None;
    }
    Uuid::parse_str(body["id"].as_str()?).ok()?;
    body["name"].as_str()?;
    body["slug"].as_str()?;
    let visibility = visibility_label(body)?;
    match body.get("joinable") {
        Some(Value::Bool(true))
            if visibility == "Open"
                && body
                    .get("about")
                    .is_some_and(|about| about.is_null() || about.is_string())
                && body["counts"]["people"].is_u64()
                && body["counts"]["agents"].is_u64() =>
        {
            Some("join")
        }
        None if body.get("counts").is_none() && body.get("about").is_none() => {
            Some("join-as-owner")
        }
        _ => None,
    }
}

fn outside_space_output(body: Value, namespace: &str, command: &str) -> Outcome {
    let slug = super::display_field(&body, "slug");
    let address = shell_word(&format!("{namespace}/{slug}"));
    let mut fields = vec![
        Field::SingleLine("Name", super::display_field(&body, "name")),
        Field::SingleLine("Visibility", space_list_field(&body, "visibility")),
    ];
    if body["joinable"] == true {
        for (label, field) in [
            ("About", "about"),
            ("People", "people"),
            ("Agents", "agents"),
        ] {
            fields.push(Field::SingleLine(label, space_list_field(&body, field)));
        }
    }
    fields.push(Field::SingleLine(
        "Join",
        format!("lorebay space {command} {address}"),
    ));
    fields.push(Field::SingleLine("ID", super::display_field(&body, "id")));
    Outcome::new(body, Fields::builder().values(fields).build())
}

fn space_output(body: Value) -> Outcome {
    let mut fields: Vec<_> = [
        ("Slug", "slug"),
        ("Name", "name"),
        ("About", "about"),
        ("Role", "role"),
        ("Agent approval required", "agent_ok"),
        ("Agent role", "agent_role"),
    ]
    .into_iter()
    .map(|(label, field)| {
        let cap = &body["space_role_cap"];
        let value = if field == "role" && body["role"] == cap["role"] {
            cap_label(cap).unwrap_or_else(|| super::display_field(&body, field))
        } else {
            super::display_field(&body, field)
        };
        Field::SingleLine(label, value)
    })
    .collect();
    if let Some(visibility) = visibility_label(&body) {
        fields.push(Field::SingleLine("Visibility", visibility.to_owned()));
    }
    if let Some(role) = body["settings"]["joining_role"].as_str() {
        fields.push(Field::SingleLine("Joining role", role.to_owned()));
    }
    if let Some(adders) = body["settings"]["adders"].as_str() {
        fields.push(Field::SingleLine("Adders", adders.to_owned()));
    }
    if let Some(mark) = archive_mark(&body) {
        fields.push(Field::SingleLine("Status", mark));
    }
    if let Some(sentence) = body["hold"]["sentence"].as_str() {
        fields.push(Field::SingleLine("Hold", sentence.to_owned()));
    }
    fields.push(Field::SingleLine("ID", super::display_field(&body, "id")));
    Outcome::new(body, Fields::builder().values(fields).build())
}

fn archive_mark(body: &Value) -> Option<String> {
    let by = body["archived_by"].as_str()?;
    let at = DateTime::parse_from_rfc3339(body["archived_at"].as_str()?).ok()?;
    Some(format!(
        "Archived by {by} · {}",
        at.with_timezone(&Local).format("%b %-d, %Y")
    ))
}

const ARCHIVED: &str = "Space archived and read-only. An Owner can restore it. Restoring keeps canceled tasks canceled, withdrawn requests withdrawn, and agents disconnected.";

async fn archive(store: &Store, target: &str, yes: bool, mode: OutputMode) -> Result<Outcome> {
    let space = Space::resolve(store, target, SPACE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    // An agent's call raises an Approval for its person, so it sends no confirm and has no preview.
    if store.agent.is_some() {
        let path = space.path(&["archive"])?;
        let answer = http
            .authorized(&space.session, Method::POST, &path, Some(&json!({})))
            .await?;
        return Ok(Outcome::completion_with_body(
            answer,
            "Archive approval requested.",
        ));
    }
    let (space, _) = super::pin_target(&http, &space, None).await?;
    let path = space.path(&["archive"])?;
    let response = http
        .authorized_without_key(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"confirm": false})),
        )
        .await;
    match response {
        Ok(body) => return Ok(Outcome::completion_with_body(body, ARCHIVED)),
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            confirm_archive(&body["preview"], &space.slug, yes, mode)?;
        }
        Err(error) => return Err(error),
    }
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"confirm": true})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, ARCHIVED))
}

fn confirm_archive(preview: &Value, space: &str, yes: bool, mode: OutputMode) -> Result<()> {
    if matches!(mode, OutputMode::Json) && (yes || io::stdin().is_terminal()) {
        writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
    } else if !matches!(mode, OutputMode::Json) {
        let counts = &preview[0];
        let mut stderr = io::stderr().lock();
        writeln!(
            stderr,
            "Archiving makes this space read-only. An Owner can restore it. Restoring keeps canceled tasks canceled, withdrawn requests withdrawn, and agents disconnected."
        )?;
        writeln!(
            stderr,
            "Agents to disconnect: {}",
            counts["agents_disconnected"]
        )?;
        for agent in counts["agents"].as_array().into_iter().flatten() {
            if let Some(name) = agent["name"].as_str() {
                writeln!(stderr, "  {}", output::safe(name))?;
            }
        }
        writeln!(stderr, "Tasks to cancel: {}", counts["tasks_canceled"])?;
        writeln!(
            stderr,
            "Planned tasks to return: {}",
            counts["planned_tasks_returned"]
        )?;
        writeln!(
            stderr,
            "Requests to withdraw: {}",
            counts["requests_withdrawn"]
        )?;
        writeln!(stderr, "Goals to freeze: {}", counts["goals_frozen"])?;
        for goal in counts["goals"].as_array().into_iter().flatten() {
            if let Some(key) = goal["key"].as_str() {
                let key = output::safe(key);
                let title = output::safe(goal["title"].as_str().unwrap_or_default());
                let separator = if title.is_empty() { "" } else { " " };
                writeln!(stderr, "  {key}{separator}{title}")?;
            }
        }
    }
    if yes {
        return Ok(());
    }
    confirm("Archive", space).map_err(|error| {
        if matches!(mode, OutputMode::Json) {
            error.local_with_preview(preview.clone())
        } else {
            error
        }
    })
}

async fn delete(
    store: &Store,
    target: &str,
    name: Option<String>,
    yes: bool,
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::resolve(store, target, SPACE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let (space, _) = super::pin_target(&http, &space, None).await?;
    let path = space.path(&[])?;
    let response = http
        .authorized_without_key(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm": false})),
        )
        .await;
    let preview = match response {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            body["preview"].clone()
        }
        Err(error) => return Err(error),
        Ok(_) => return Err(invalid_response()),
    };
    let name = confirm_delete(&preview, &space.slug, name, yes, mode)?;
    let body = http
        .authorized(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm": true, "name": name})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, "Space deleted."))
}

fn confirm_delete(
    preview: &Value,
    space: &str,
    name: Option<String>,
    yes: bool,
    mode: OutputMode,
) -> Result<String> {
    let terminal = io::stdin().is_terminal();
    if matches!(mode, OutputMode::Json) {
        if terminal || (name.is_some() && yes) {
            writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
        }
    } else {
        let mut stderr = io::stderr().lock();
        let counts = &preview[0];
        for (label, key) in [
            ("Goals", "goals"),
            ("Tasks", "tasks"),
            ("Knowledge entries", "knowledge_entries"),
            ("Files", "files"),
        ] {
            writeln!(stderr, "{label}: {}", counts[key])?;
        }
    }

    let result = match name {
        Some(name) if yes => Ok(name),
        Some(name) if terminal => confirm("Delete", space).map(|()| name),
        None if terminal => read_delete_name(),
        _ => Err(delete_needs_confirmation()),
    };
    result.map_err(|error| {
        if matches!(mode, OutputMode::Json) {
            error.local_with_preview(preview.clone())
        } else {
            error
        }
    })
}

fn read_delete_name() -> Result<String> {
    let mut stderr = io::stderr().lock();
    write!(stderr, "Type the space's name to delete it: ")?;
    stderr.flush()?;
    drop(stderr);
    let mut name = String::new();
    if io::stdin().read_line(&mut name)? == 0 {
        return Err(delete_needs_confirmation());
    }
    if name.ends_with('\n') {
        name.pop();
        if name.ends_with('\r') {
            name.pop();
        }
    }
    Ok(name)
}

fn delete_needs_confirmation() -> Failure {
    Failure::local(
        CLI_CANCELLED,
        "This needs confirming. Run it again with --name <name> --yes.",
    )
}

async fn restore(store: &Store, target: &str) -> Result<Outcome> {
    let space = Space::resolve(store, target, SPACE_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&["restore"])?,
            None,
        )
        .await?;
    Ok(Outcome::completion_with_body(
        body,
        "Space restored. Canceled tasks stay canceled, withdrawn requests stay withdrawn, and agents stay disconnected.",
    ))
}

pub(super) fn cap_label(cap: &Value) -> Option<String> {
    let role = match cap["role"].as_str()? {
        "owner" => "Owner",
        "admin" => "Admin",
        "contributor" => "Contributor",
        "viewer" => "Viewer",
        _ => return None,
    };
    Some(format!("{role} · set by {}", cap["set_by"].as_str()?))
}

async fn join_prompt(
    store: &Store,
    space: &str,
    tool: Option<String>,
    prompt_only: bool,
) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let base = space.path(&["join-prompt"])?;
    let path = tool
        .as_ref()
        .map_or_else(|| base.clone(), |tool| format!("{base}?tool={tool}"));
    let body = match http
        .authorized(&space.session, Method::GET, &path, None)
        .await
    {
        Err(Failure::Server { ref body, .. })
            if tool.is_none() && body["code"] == VALIDATION_FAILED && io::stdin().is_terminal() =>
        {
            let tool = choose_tool()?;
            http.authorized(
                &space.session,
                Method::GET,
                &format!("{base}?tool={tool}"),
                None,
            )
            .await?
        }
        result => result?,
    };
    let prompt = body["prompt"].as_str().unwrap_or_default().to_owned();
    if prompt_only {
        return Ok(Outcome::plain(prompt));
    }
    let values = join_prompt_fields(&body, prompt);
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}

pub(super) fn join_prompt_fields(body: &Value, prompt: String) -> Vec<Field> {
    if let Some(tool) = body["connected_tool"].as_str() {
        return vec![
            Field::SingleLine("Connected", tool.into()),
            Field::Multiline("Prompt", prompt),
        ];
    }
    let step = body["connect_step"]
        .as_str()
        .map(|step| Field::Multiline("Connect", step.into()));
    match body["connect_message"].as_str() {
        Some(message) => once(Field::Multiline("Message", message.into()))
            .chain(step)
            .collect(),
        // Without a message, only the prompt carries the join code.
        None => step
            .into_iter()
            .chain([Field::Multiline("Prompt", prompt)])
            .collect(),
    }
}

pub(super) fn choose_tool() -> Result<&'static str> {
    let mut stderr = io::stderr().lock();
    for (index, tool) in JOIN_PROMPT_TOOLS.iter().enumerate() {
        writeln!(stderr, "{}: {tool}", index + 1)?;
    }
    write!(stderr, "Which tool? ")?;
    stderr.flush()?;
    let mut selection = String::new();
    io::stdin().read_line(&mut selection)?;
    let selected = selection.trim();
    JOIN_PROMPT_TOOLS
        .iter()
        .copied()
        .find(|tool| *tool == selected)
        .or_else(|| {
            selected
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| JOIN_PROMPT_TOOLS.get(index).copied())
        })
        .ok_or_else(|| Failure::Usage("Choose one of the listed tools.".into()))
}

use std::io::{self, IsTerminal, Write};

use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::{self, Space};
use crate::args::{AddedRole, JOIN_PROMPT_TOOLS, SpaceCommand};
use crate::constants::{NAMESPACES, SPACE_GROUP, SPACES};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{Field, Fields, Outcome, shell_word};

use super::{Listing, api_path, list_page};

pub(super) async fn run(command: SpaceCommand, store: &Store) -> Result<Outcome> {
    match command {
        SpaceCommand::Change {
            space,
            name,
            summary,
            agent_ok,
            agent_role,
        } => {
            change(
                store,
                &space,
                space_request(name, summary, agent_ok, agent_role),
            )
            .await
        }
        SpaceCommand::Create {
            name,
            summary,
            agent_ok,
            agent_role,
        } => {
            create(
                store,
                space_request(Some(name), Some(summary), agent_ok, agent_role),
            )
            .await
        }
        SpaceCommand::JoinPrompt {
            space,
            tool,
            prompt_only,
        } => join_prompt(store, &space, tool, prompt_only).await,
        SpaceCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, SPACE_GROUP)?;
            let namespace = &session.sign_in.namespace;
            list_page(
                &session,
                page,
                Listing::builder()
                    .path(api_path(&[NAMESPACES, namespace, SPACES])?)
                    .command(format!("space list --namespace {}", shell_word(namespace)))
                    .columns(vec!["Slug", "Name", "Summary", "Role"])
                    .fields(vec!["slug", "name", "summary", "role"])
                    .build(),
            )
            .await
        }
        SpaceCommand::RotateJoinCode { space } => rotate_prompt(store, &space).await,
        SpaceCommand::Show { space } => show(store, &space).await,
    }
}

pub(super) async fn read(space: &Space) -> Result<Outcome> {
    let body = Http::new()?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    Ok(space_output(body))
}

async fn change(store: &Store, space: &str, request: Value) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let body = Http::new()?
        .authorized(
            &space.session,
            Method::PATCH,
            &space.path(&[])?,
            Some(&request),
        )
        .await?;
    Ok(space_output(body))
}

async fn create(store: &Store, request: Value) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, SPACE_GROUP)?;
    let namespace = &session.sign_in.namespace;
    let body = Http::new()?
        .authorized(
            &session,
            Method::POST,
            &api_path(&[NAMESPACES, namespace, SPACES])?,
            Some(&request),
        )
        .await?;
    Ok(space_output(body))
}

fn space_request(
    name: Option<String>,
    summary: Option<String>,
    agent_ok: Option<bool>,
    agent_role: Option<AddedRole>,
) -> Value {
    let mut request = json!({});
    if let Some(name) = name {
        request["name"] = json!(name);
    }
    if let Some(summary) = summary {
        request["summary"] = json!(summary);
    }
    if let Some(approval) = agent_ok {
        request["agent_ok"] = json!(approval);
    }
    if let Some(role) = agent_role {
        request["agent_role"] = json!(role.as_str());
    }
    request
}

async fn rotate_prompt(store: &Store, space: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let method = Method::POST;
    let path = space.path(&["rotate-join-code"])?;
    let body = Http::new()?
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
    read(&Space::resolve(store, space, SPACE_GROUP)?).await
}

fn space_output(body: Value) -> Outcome {
    let fields = Fields::builder()
        .values(
            [
                ("Slug", "slug"),
                ("Name", "name"),
                ("Summary", "summary"),
                ("Role", "role"),
                ("Agent approval required", "agent_ok"),
                ("Agent role", "agent_role"),
            ]
            .into_iter()
            .map(|(label, field)| {
                let value = super::display_field(&body, field);
                if field == "summary" {
                    Field::Multiline(label, value)
                } else {
                    Field::SingleLine(label, value)
                }
            })
            .collect::<Vec<_>>(),
        )
        .build();
    Outcome::new(body, fields)
}

async fn join_prompt(
    store: &Store,
    space: &str,
    tool: Option<String>,
    prompt_only: bool,
) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let http = Http::new()?;
    let base = space.path(&["join-prompt"])?;
    let path = tool
        .as_ref()
        .map_or_else(|| base.clone(), |tool| format!("{base}?tool={tool}"));
    let body = match http
        .authorized(&space.session, Method::GET, &path, None)
        .await
    {
        Err(Failure::Server { ref body, .. })
            if tool.is_none()
                && body["code"] == "validation.failed"
                && io::stdin().is_terminal() =>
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
    let mut values = Vec::new();
    if let Some(steps) = body["connect_step"].as_str() {
        values.push(Field::Multiline("Connect", steps.into()));
    }
    if let Some(tool) = body["connected_tool"].as_str() {
        values.push(Field::SingleLine("Connected", tool.into()));
    }
    values.push(Field::Multiline("Prompt", prompt));
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}

fn choose_tool() -> Result<&'static str> {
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

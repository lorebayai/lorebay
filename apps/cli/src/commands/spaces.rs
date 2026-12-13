use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::{self, Space};
use crate::args::{AddedRole, SpaceCommand};
use crate::constants::{NAMESPACES, SPACE_GROUP, SPACES};
use crate::credentials::Store;
use crate::error::Result;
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
        SpaceCommand::JoinPrompt { space } => prompt(store, &space, false).await,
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
        SpaceCommand::RotateJoinCode { space } => prompt(store, &space, true).await,
        SpaceCommand::Show { space } => show(store, &space).await,
    }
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

async fn prompt(store: &Store, space: &str, rotate: bool) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let (method, path) = if rotate {
        (Method::POST, space.path(&["rotate-join-code"])?)
    } else {
        (Method::GET, space.path(&["join-prompt"])?)
    };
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
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let body = Http::new()?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    Ok(space_output(body))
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

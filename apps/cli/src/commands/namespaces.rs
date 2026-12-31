use std::io::{self, IsTerminal};

use reqwest::Method;
use serde_json::Value;

use crate::addressing::{resolve_namespace_sign_in, resolve_sign_in};
use crate::agent_shell;
use crate::args::{NamespaceCommand, Page};
use crate::constants::{NAMESPACE_GROUP, NAMESPACES};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{Field, Fields, Outcome, shell_word};

use super::{Listing, api_path, display_field, display_value, page_outcome, read_page};

pub(super) async fn run(command: NamespaceCommand, store: &Store) -> Result<Outcome> {
    match command {
        NamespaceCommand::JoinPrompt {
            name,
            tool,
            prompt_only,
        } => join_prompt(store, &name, tool, prompt_only).await,
        NamespaceCommand::List(page) => list(store, page).await,
        NamespaceCommand::Show { name } => show(store, &name).await,
    }
}

pub(super) async fn read(session: &Session) -> Result<Value> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace])?;
    Http::for_session(session)?
        .authorized(session, Method::GET, &path, None)
        .await
}

async fn list(store: &Store, page: Page) -> Result<Outcome> {
    let session = resolve_sign_in(store, NAMESPACE_GROUP).await?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "namespace list", None).await;
    }
    let mut listing = Listing::builder()
        .path(api_path(&[NAMESPACES])?)
        .command(String::new())
        .columns(vec!["Slug", "Name", "Kind", "Role", "Waiting", "ID"])
        .fields(vec!["slug", "name", "kind", "role", "waiting", "id"])
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let named: Vec<_> = body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| Some((item["id"].as_str()?, item["slug"].as_str()?)))
        .collect();
    session.store.keep_slugs(&session.sign_in, &named).await?;
    // The next page's command names the slug just saved, which the old one no longer matches.
    let own = named
        .iter()
        .find(|(id, _)| *id == session.sign_in.namespace);
    let slug = own.map_or(session.sign_in.slug.as_str(), |(_, slug)| slug);
    listing.command = format!("namespace list --namespace {}", shell_word(slug));
    page_outcome(&listing, &body)
}

async fn show(store: &Store, name: &str) -> Result<Outcome> {
    let session = resolve_namespace_sign_in(store, name, NAMESPACE_GROUP).await?;
    let namespace = read(&session).await?;
    if let (Some(id), Some(slug)) = (namespace["id"].as_str(), namespace["slug"].as_str()) {
        session
            .store
            .keep_slugs(&session.sign_in, &[(id, slug)])
            .await?;
    }
    let mut values: Vec<_> = [
        ("Name", "name"),
        ("Slug", "slug"),
        ("Kind", "kind"),
        ("Address", "address"),
        ("Role", "role"),
    ]
    .into_iter()
    .filter(|(_, field)| !namespace[*field].is_null())
    .map(|(label, field)| Field::SingleLine(label, display_field(&namespace, field)))
    .collect();
    let permissions: Vec<_> = namespace["permissions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(display_value)
        .collect();
    let permissions = if permissions.is_empty() {
        "none".to_owned()
    } else {
        permissions.join(", ")
    };
    values.push(Field::SingleLine("Permissions", permissions));
    values.push(Field::SingleLine("ID", display_field(&namespace, "id")));
    Ok(Outcome::new(
        namespace,
        Fields::builder().values(values).build(),
    ))
}

async fn join_prompt(
    store: &Store,
    name: &str,
    tool: Option<String>,
    prompt_only: bool,
) -> Result<Outcome> {
    let session = resolve_namespace_sign_in(store, name, NAMESPACE_GROUP).await?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "namespace join-prompt", None).await;
    }
    let http = Http::for_session(&session)?;
    let base = api_path(&[NAMESPACES, &session.sign_in.namespace, "join-prompt"])?;
    let path = tool
        .as_ref()
        .map_or_else(|| base.clone(), |tool| format!("{base}?tool={tool}"));
    let mut body = http.authorized(&session, Method::GET, &path, None).await?;
    if body["prompt"].is_null() && body["connect_message"].is_null() {
        let slug = body["namespace"]["slug"]
            .as_str()
            .unwrap_or(&session.sign_in.slug);
        return Ok(Outcome::plain(format!(
            "There is no prompt to paste: you can't create a space in {slug}."
        )));
    }
    if tool.is_none() && body["connected_tool"].is_null() && body["last_named_tool"].is_null() {
        if !io::stdin().is_terminal() {
            return Err(Failure::Usage("Name your tool with --tool: claude-app, claude-code, codex, cursor, copilot-cli, gemini-cli, antigravity or other.".into()));
        }
        let tool = super::spaces::choose_tool()?;
        body = http
            .authorized(&session, Method::GET, &format!("{base}?tool={tool}"), None)
            .await?;
    }
    let prompt = body["prompt"].as_str().unwrap_or_default().to_owned();
    if prompt_only {
        return Ok(Outcome::plain(prompt));
    }
    let values = super::spaces::join_prompt_fields(&body, prompt);
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}

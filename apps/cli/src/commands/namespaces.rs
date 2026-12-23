use reqwest::Method;
use serde_json::Value;

use crate::addressing::{resolve_namespace_sign_in, resolve_sign_in};
use crate::agent_shell;
use crate::args::{NamespaceCommand, Page};
use crate::constants::{CLI_USAGE, NAMESPACE_GROUP, NAMESPACES};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{Field, Fields, Outcome, shell_word};

use super::{Listing, api_path, display_field, display_value, list_page};

pub(super) async fn run(command: NamespaceCommand, store: &Store) -> Result<Outcome> {
    match command {
        NamespaceCommand::List(page) => list(store, page).await,
        NamespaceCommand::Show { slug } => show(store, &slug).await,
    }
}

pub(super) async fn read(session: &Session) -> Result<Value> {
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace])?;
    Http::new()?
        .authorized(session, Method::GET, &path, None)
        .await
}

async fn list(store: &Store, page: Page) -> Result<Outcome> {
    let session = resolve_sign_in(store, NAMESPACE_GROUP)?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, "namespace list", None).await;
    }
    let namespace = shell_word(&session.sign_in.namespace);
    list_page(
        &session,
        page,
        Listing::builder()
            .path(api_path(&[NAMESPACES])?)
            .command(format!("namespace list --namespace {namespace}"))
            .columns(vec!["Slug", "Name", "Kind", "Role", "Waiting"])
            .fields(vec!["slug", "name", "kind", "role", "waiting"])
            .build(),
    )
    .await
}

async fn show(store: &Store, slug: &str) -> Result<Outcome> {
    if store
        .namespace
        .as_deref()
        .is_some_and(|named| named != slug)
    {
        return Err(Failure::local(
            CLI_USAGE,
            "The argument and --namespace name different namespaces.",
        ));
    }
    let session = resolve_namespace_sign_in(store, slug, NAMESPACE_GROUP)?;
    let namespace = read(&session).await?;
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
    Ok(Outcome::new(
        namespace,
        Fields::builder().values(values).build(),
    ))
}

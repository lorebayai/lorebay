use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::{self, Space};
use crate::args::SpaceCommand;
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
        } => change(store, &space, name, summary).await,
        SpaceCommand::Create { name, summary } => create(store, name, summary).await,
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
        SpaceCommand::Show { space } => show(store, &space).await,
    }
}

async fn change(
    store: &Store,
    space: &str,
    name: Option<String>,
    summary: Option<String>,
) -> Result<Outcome> {
    let space = Space::resolve(store, space, SPACE_GROUP)?;
    let mut request = json!({});
    if let Some(name) = name {
        request["name"] = json!(name);
    }
    if let Some(summary) = summary {
        request["summary"] = json!(summary);
    }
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

async fn create(store: &Store, name: String, summary: String) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, SPACE_GROUP)?;
    let namespace = &session.sign_in.namespace;
    let body = Http::new()?
        .authorized(
            &session,
            Method::POST,
            &api_path(&[NAMESPACES, namespace, SPACES])?,
            Some(&json!({"name": name, "summary": summary})),
        )
        .await?;
    Ok(space_output(body))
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
            ]
            .into_iter()
            .map(|(label, field)| {
                let value = body[field].as_str().unwrap_or_default().to_owned();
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

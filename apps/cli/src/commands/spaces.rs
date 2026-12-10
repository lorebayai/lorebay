use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::{self, Space};
use crate::args::SpaceCommand;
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
            list_page(
                store,
                page,
                Listing::builder()
                    .path(api_path(&[
                        "namespaces",
                        &addressing::namespace(store, "space")?,
                        SPACES,
                    ])?)
                    .command(format!(
                        "space list --namespace {}",
                        shell_word(&addressing::namespace(store, "space")?)
                    ))
                    .columns(vec!["Slug", "Name", "Summary", "Role"])
                    .fields(vec!["slug", "name", "summary", "role"])
                    .build(),
            )
            .await
        }
        SpaceCommand::Show { space } => show(store, &space).await,
    }
}

const SPACES: &str = "spaces";

async fn change(
    store: &Store,
    space: &str,
    name: Option<String>,
    summary: Option<String>,
) -> Result<Outcome> {
    let space = Space::resolve(store, space, "space")?;
    let mut request = json!({});
    if let Some(name) = name {
        request["name"] = json!(name);
    }
    if let Some(summary) = summary {
        request["summary"] = json!(summary);
    }
    let body = Http::new()?
        .authorized(
            &space.store,
            Method::PATCH,
            &space.path(&[])?,
            Some(&request),
        )
        .await?;
    Ok(space_output(body))
}

async fn create(store: &Store, name: String, summary: String) -> Result<Outcome> {
    let namespace = addressing::namespace(store, "space")?;
    let body = Http::new()?
        .authorized(
            store,
            Method::POST,
            &api_path(&["namespaces", &namespace, SPACES])?,
            Some(&json!({"name": name, "summary": summary})),
        )
        .await?;
    Ok(space_output(body))
}

async fn show(store: &Store, space: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, "space")?;
    let body = Http::new()?
        .authorized(&space.store, Method::GET, &space.path(&[])?, None)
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

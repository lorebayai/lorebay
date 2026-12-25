use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::addressing;
use crate::agent_shell;
use crate::args::{OrgRole, OutputMode, PersonCommand};
use crate::constants::{NAMESPACES, PERSON_GROUP};
use crate::credentials::Store;
use crate::error::Result;
use crate::http::Http;
use crate::output::{Field, Fields, Outcome, shell_word};

use super::{Listing, api_path, display_field, list_page_with_total, person_add, person_remove};

pub(super) async fn run(
    command: PersonCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    match command {
        PersonCommand::Add { name, id, username } => {
            if let Some(agent) = &store.agent {
                return agent_shell::refuse_person_only(store, agent, "person add", None).await;
            }
            person_add::run(store, name, id, username).await
        }
        PersonCommand::Change { person, name, role } => change(store, &person, name, role).await,
        PersonCommand::Remove { person, id, yes } => {
            if let Some(agent) = &store.agent {
                return agent_shell::refuse_person_only(store, agent, "person remove", None).await;
            }
            person_remove::run(store, person, id, yes, mode).await
        }
        PersonCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, PERSON_GROUP)?;
            let namespace = &session.sign_in.namespace;
            list_page_with_total(
                &session,
                page,
                mode,
                Listing::builder()
                    .path(api_path(&[NAMESPACES, namespace, USERS])?)
                    .command(format!(
                        "person list --namespace {}",
                        shell_word(&session.sign_in.slug)
                    ))
                    .columns(vec!["Username"])
                    .fields(vec!["username"])
                    .build(),
            )
            .await
        }
    }
}

const USERS: &str = "people";

async fn change(
    store: &Store,
    person: &str,
    name: Option<String>,
    role: Option<OrgRole>,
) -> Result<Outcome> {
    api_path(&[person])?;
    let session = addressing::resolve_sign_in(store, PERSON_GROUP)?;
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, USERS, person])?;
    let mut request = Map::new();
    if let Some(name) = name {
        request.insert("name".to_owned(), json!(name));
    }
    if let Some(role) = role {
        request.insert("role".to_owned(), json!(role.as_str()));
    }
    let body = Http::new()?
        .authorized(
            &session,
            Method::PATCH,
            &path,
            Some(&Value::Object(request)),
        )
        .await?;
    let record = &body["person"];
    let values = [
        ("Name", "name"),
        ("Username", "username"),
        ("Role", "role"),
        ("ID", "id"),
    ]
    .into_iter()
    .filter(|(_, field)| !record[*field].is_null())
    .map(|(label, field)| Field::SingleLine(label, display_field(record, field)))
    .collect::<Vec<_>>();
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}

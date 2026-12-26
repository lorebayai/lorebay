use reqwest::Method;
use serde_json::{Map, Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing;
use crate::agent_shell;
use crate::args::{OrgRole, OutputMode, PersonCommand, ServerCommand};
use crate::constants::{
    NAMESPACES, NOT_FOUND_GENERIC, PERSON_GROUP, SERVER_GROUP, SERVER_SETTINGS_SURFACE,
    SETUP_LINK_PERSON_ONLY, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, required_text};
use crate::output::{Field, Fields, Outcome, safe, shell_word};
use crate::writes::WriteKey;

use super::{
    Listing, api_path, display_field, display_time, list_page_with_total, namespaces, person_add,
    person_remove,
};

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

pub(super) async fn server(command: ServerCommand, store: &Store) -> Result<Outcome> {
    match command {
        ServerCommand::SetupLink { person } => setup_link(store, &person).await,
    }
}

const USERS: &str = "people";

/// Resets a person's sign-in and prints the link that sets their new password.
async fn setup_link(store: &Store, person: &str) -> Result<Outcome> {
    if let Some(agent) = &store.agent {
        let sponsor = agent_shell::read_names(store, agent).await?.sponsor_name;
        return Err(Failure::local(
            SETUP_LINK_PERSON_ONLY,
            format!(
                "A setup link is printed only to a person's own CLI sign-in, so {sponsor} runs it there."
            ),
        ));
    }
    let session =
        addressing::resolve_sign_in_for_surface(store, SERVER_GROUP, SERVER_SETTINGS_SURFACE)?;
    let http = Http::new()?;
    let account = account_argument(&http, &session, person).await?;
    let path = api_path(&["server", "accounts", &account, "setup-links"])?;
    let write = WriteKey::begin(store, &session.sign_in, None).await?;
    let result = http
        .authorized_keyed(&session, (Method::POST, &path), None, &write)
        .await;
    let exit = result.as_ref().map_or_else(Failure::exit_code, |_| 0);
    write.finish(store, exit).await?;
    printed_link(result?)
}

/// An ID as typed, else the person ID of the one person with that username or name. A person's
/// username can differ from their account's, so a name is never sent as one.
async fn account_argument(http: &Http, session: &Session, person: &str) -> Result<String> {
    if Uuid::parse_str(person).is_ok() {
        return Ok(person.to_owned());
    }
    if namespaces::read(session).await?["kind"] != "org" {
        return Err(Failure::local(
            NOT_FOUND_GENERIC,
            "Name a person of an org with --namespace <org>, or use their ID.",
        ));
    }
    let mut matches = people_called(http, session, person).await?;
    match matches.len() {
        0 => Err(Failure::local(
            NOT_FOUND_GENERIC,
            format!("No one named {} is in this org.", safe(person)),
        )),
        1 => Ok(required_text(&matches.remove(0), "id")?.to_owned()),
        _ => Err(several_people(person, &matches)?),
    }
}

/// Current and former people, since the server's `find` matches names alone.
async fn people_called(http: &Http, session: &Session, person: &str) -> Result<Vec<Value>> {
    let wanted = person.to_lowercase();
    let people = api_path(&[NAMESPACES, &session.sign_in.namespace, USERS])?;
    let mut found = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("former", "true");
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let path = format!("{people}?{}", query.finish());
        let page = http.authorized(session, Method::GET, &path, None).await?;
        let matching = page["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|one| {
                ["username", "name"].into_iter().any(|field| {
                    one[field]
                        .as_str()
                        .is_some_and(|value| value.to_lowercase() == wanted)
                })
            });
        found.extend(matching.cloned());
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Ok(found);
        }
    }
}

fn several_people(person: &str, matches: &[Value]) -> Result<Failure> {
    let mut choices = Vec::new();
    for one in matches {
        choices.push(format!(
            "{} · {} · @{}",
            required_text(one, "name")?,
            required_text(one, "id")?,
            one["username"].as_str().unwrap_or_default()
        ));
    }
    Ok(Failure::server(json!({
        "code": VALIDATION_FAILED,
        "detail": format!(
            "Several people match {}. Run it again with one of these IDs: {}",
            safe(person),
            safe(&choices.join("; "))
        ),
        "exit_code": 2,
    })))
}

fn printed_link(body: Value) -> Result<Outcome> {
    let message = required_text(&body, "message")?.to_owned();
    let mut lines = Vec::new();
    if let Some(link) = body.get("setup_link") {
        lines.push(format!(
            "Setup link for {}, good once until {}:",
            required_text(link, "username")?,
            display_time(&link["expires_at"])
        ));
        lines.push(required_text(link, "url")?.to_owned());
    }
    for field in ["next", "notice"] {
        lines.extend(body[field].as_str().map(str::to_owned));
    }
    Ok(lines
        .into_iter()
        .fold(Outcome::sentence(body, message), Outcome::with_human_footer))
}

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

use lorebay_types::{Reference, ReferenceError, is_id_shaped};
use reqwest::Method;
use serde_json::{Map, Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use crate::addressing;
use crate::agent_shell;
use crate::args::{OrgRole, OutputMode, PersonCommand, ServerCommand};
use crate::constants::{
    NAMESPACES, NOT_FOUND_GENERIC, PERSON_GROUP, SERVER_GROUP, SERVER_SETTINGS_SURFACE,
    SETUP_LINK_PERSON_ONLY, SETUP_LINK_VERB, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{Field, Fields, Outcome, safe, shell_word};
use crate::writes::{WriteKey, bound_elsewhere};

use super::{
    Listing, api_path, display_field, display_time, list_page_with_total, namespaces, person_add,
    person_remove,
};

pub(super) enum PeopleScope {
    Current,
    IncludingFormer,
}

pub(super) async fn run(
    command: PersonCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    match command {
        PersonCommand::Add { name, id, username } => {
            person_add::run(store, name, id, username).await
        }
        PersonCommand::Change { person, name, role } => change(store, &person, name, role).await,
        PersonCommand::Remove {
            person,
            id,
            yes,
            confirmation,
        } => person_remove::run(store, person, id, (yes, confirmation), mode).await,
        PersonCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, PERSON_GROUP).await?;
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
                    .columns(vec!["Name", "Username"])
                    .fields(vec!["name", "username"])
                    .build(),
            )
            .await
        }
    }
}

pub(super) async fn server(command: ServerCommand, store: &Store) -> Result<Outcome> {
    match command {
        ServerCommand::SetupLink { person, id } => {
            setup_link(store, person.as_deref(), id.as_deref()).await
        }
    }
}

const USERS: &str = "people";

/// Resets a person's sign-in and prints the link that sets their new password.
async fn setup_link(store: &Store, person: Option<&str>, id: Option<&str>) -> Result<Outcome> {
    let session =
        addressing::resolve_sign_in_for_surface(store, SERVER_GROUP, SERVER_SETTINGS_SURFACE)
            .await?;
    if !session.sign_in.lists_command(SERVER_GROUP, SETUP_LINK_VERB) {
        return Err(super::unsupported(&[SERVER_GROUP.to_owned()]));
    }
    if let Some(agent) = &store.agent {
        let sponsor = agent_shell::read_names(store, agent).await?.sponsor_name;
        return Err(Failure::local(
            SETUP_LINK_PERSON_ONLY,
            format!(
                "A setup link is printed only to a person's own CLI sign-in, so {sponsor} runs it there."
            ),
        ));
    }
    let http = Http::for_session(&session)?;
    let account = match WriteKey::saved_target(store, &session.sign_in).await? {
        Some(saved) => saved.id,
        None => account_argument(&http, &session, person, id).await?,
    };
    let path = api_path(&["server", "accounts", &account.to_string(), "setup-links"])?;
    let write = WriteKey::begin_with_target(store, &session.sign_in).await?;
    if write
        .bind_target(store, WriteTarget::builder().id(account).build())
        .await?
        .id
        != account
    {
        return Err(bound_elsewhere());
    }
    let result = http
        .authorized_keyed(&session, (Method::POST, &path), None, &write)
        .await;
    let exit = result.as_ref().map_or_else(Failure::exit_code, |_| 0);
    write.finish(store, exit).await?;
    printed_link(result?)
}

async fn account_argument(
    http: &Http,
    session: &Session,
    person: Option<&str>,
    id: Option<&str>,
) -> Result<Uuid> {
    let id = id.map(canonical_id).transpose()?;
    let Some(person) = person else {
        return id.ok_or_else(Failure::not_found);
    };
    let reference = Reference::parse(person);
    match (reference, id) {
        (Reference::Id(positional), option) if option.is_none_or(|id| id == positional) => {
            return Ok(positional);
        }
        (Reference::Name(name), _) if is_id_shaped(name) => return Err(Failure::not_found()),
        _ => {}
    }
    if namespaces::read(session).await?["kind"] != "org" {
        return Err(Failure::local(
            NOT_FOUND_GENERIC,
            "Name a person of an org with --namespace <org>, or use their ID.",
        ));
    }
    if let Some(id) = id {
        return matching_selectors(http, session, reference, id).await;
    }
    let matches = people_called(http, session, person, PeopleScope::IncludingFormer).await?;
    match matches.as_slice() {
        [] => Err(Failure::local(
            NOT_FOUND_GENERIC,
            format!("No one named {} is in this org.", safe(person)),
        )),
        [one] => canonical_id(required_text(one, "id")?).map_err(|_| invalid_response()),
        _ => Err(several_people(person, &matches)?),
    }
}

async fn matching_selectors(
    http: &Http,
    session: &Session,
    reference: Reference<'_>,
    id: Uuid,
) -> Result<Uuid> {
    let id_text = id.to_string();
    require_visible_person(http, session, &id_text).await?;
    let matches = match reference {
        Reference::Id(other) => {
            if other != id {
                require_visible_person(http, session, &other.to_string()).await?;
            }
            other == id
        }
        Reference::Name(name) => {
            let people = people_called(http, session, name, PeopleScope::IncludingFormer).await?;
            if people.is_empty() {
                return Err(Failure::not_found());
            }
            people.iter().any(|person| person["id"] == id_text)
        }
    };
    matches.then_some(id).ok_or_else(disagree)
}

async fn require_visible_person(http: &Http, session: &Session, id: &str) -> Result<()> {
    let people = api_path(&[NAMESPACES, &session.sign_in.namespace, USERS])?;
    let path = format!("{people}?former=true&person_id={id}");
    let page = http.authorized(session, Method::GET, &path, None).await?;
    if page["items"][0]["id"] == id {
        Ok(())
    } else {
        Err(Failure::not_found())
    }
}

fn canonical_id(value: &str) -> Result<Uuid> {
    match Reference::parse(value) {
        Reference::Id(id) => Ok(id),
        Reference::Name(_) => Err(Failure::not_found()),
    }
}

fn disagree() -> Failure {
    Failure::server(json!({
        "code": VALIDATION_FAILED,
        "detail": "Check the person and ID.",
        "errors": [{"field": "id", "code": "disagree", "detail": ReferenceError::Disagree.to_string()}],
        "status": 422,
        "exit_code": 2
    }))
}

// The server's `find` matches names alone, so exact username matches need the directory.
pub(super) async fn people_called(
    http: &Http,
    session: &Session,
    person: &str,
    scope: PeopleScope,
) -> Result<Vec<Value>> {
    let wanted = person.to_lowercase();
    let people = api_path(&[NAMESPACES, &session.sign_in.namespace, USERS])?;
    let former = matches!(scope, PeopleScope::IncludingFormer).to_string();
    let mut found = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("former", &former);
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
    let account = required_text(&body["account"], "id")?;
    let mut lines = vec![format!("Account ID: {account}")];
    if let Some(person) = body["account"]["person_id"].as_str() {
        lines.push(format!("Person ID: {person}"));
    }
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
    let session = addressing::resolve_sign_in(store, PERSON_GROUP).await?;
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, USERS, person])?;
    let mut request = Map::new();
    if let Some(name) = name {
        request.insert("name".to_owned(), json!(name));
    }
    if let Some(role) = role {
        request.insert("role".to_owned(), json!(role.as_str()));
    }
    let body = Http::for_session(&session)?
        .authorized(
            &session,
            Method::PATCH,
            &path,
            Some(&Value::Object(request)),
        )
        .await?;
    if body["outcome"] == "waiting" {
        return Ok(Outcome::completion_with_body(body, "Person changed."));
    }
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

use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::addressing;
use crate::agent_shell;
use crate::args::ProfileCommand;
use crate::constants::{
    CALLER_BROWSER_ONLY, CLI_CREDENTIALS, CLI_TIMEOUT, CODE, CONNECTION_EXIT, PROFILE_GROUP,
    PROFILE_SURFACE,
};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{Field, Fields, Outcome};

use super::display_field;

pub(super) async fn run(command: ProfileCommand, store: &Store) -> Result<Outcome> {
    match command {
        ProfileCommand::Change {
            name,
            username,
            time_zone,
            email,
        } => change(store, name, username, time_zone, email).await,
        ProfileCommand::Show => show(store).await,
    }
}

const PROFILE_PATH: &str = "/v1/me/profile";
const PROFILE_WEB_PAGE: &str = "/settings/profile";
const RENAME_UNCERTAIN: &str = "Your username may have changed. Run the same command again.";
const EMAIL_INPUT: &str = "email";

async fn show(store: &Store) -> Result<Outcome> {
    let session =
        addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE).await?;
    if let Some(agent) = &store.agent {
        let page = Some(PROFILE_WEB_PAGE);
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP, page).await;
    }
    let profile = Http::for_session(&session)?
        .authorized(&session, Method::GET, PROFILE_PATH, None)
        .await?;
    Ok(profile_outcome(profile))
}

async fn change(
    store: &Store,
    name: Option<String>,
    username: Option<String>,
    time_zone: Option<String>,
    email: Option<String>,
) -> Result<Outcome> {
    let session =
        addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE).await?;
    if let Some(agent) = &store.agent {
        let page = Some(PROFILE_WEB_PAGE);
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP, page).await;
    }
    let http = Http::for_session(&session)?;
    let others = name.is_some() || username.is_some() || time_zone.is_some();
    let request = change_request(name, username, time_zone);
    let Some(email) = email else {
        let profile = change_fields(&http, &session, &request).await?;
        return Ok(profile_outcome(profile));
    };
    if others {
        change_fields(&http, &session, &request).await?;
    }
    // Its own digest keeps a rerun's first call from taking a pending email call's key.
    let result = http
        .authorized_input(
            &session,
            (Method::PATCH, PROFILE_PATH),
            Some(&json!({"email": email})),
            Some(EMAIL_INPUT),
        )
        .await;
    result.map(profile_outcome).map_err(|mut error| {
        if others {
            error = error.context("Your other changes are saved.");
        }
        if error.body()[CODE] == CALLER_BROWSER_ONLY {
            let web = session.sign_in.bases.web.trim_end_matches('/');
            error = error.context(&format!("Open: {web}{PROFILE_WEB_PAGE}"));
        }
        error
    })
}

async fn change_fields(http: &Http, session: &Session, request: &Value) -> Result<Value> {
    let renaming = request.get("username").is_some();
    match http
        .authorized(session, Method::PATCH, PROFILE_PATH, Some(request))
        .await
    {
        Err(error) if renaming && uncertain_rename(&error) => Err(error.context(RENAME_UNCERTAIN)),
        result => result,
    }
}

fn change_request(
    name: Option<String>,
    username: Option<String>,
    time_zone: Option<String>,
) -> Value {
    let mut request = Map::new();
    for (field, value) in [
        ("name", name),
        ("username", username),
        ("time_zone", time_zone),
    ] {
        if let Some(value) = value {
            request.insert(field.to_owned(), json!(value));
        }
    }
    Value::Object(request)
}

fn uncertain_rename(error: &Failure) -> bool {
    error.exit_code() == CONNECTION_EXIT
        || matches!(
            error.body()[CODE].as_str(),
            Some(CLI_CREDENTIALS | CLI_TIMEOUT)
        )
}

fn profile_outcome(profile: Value) -> Outcome {
    let mut values = [
        ("Name", "name"),
        ("Username", "username"),
        ("Email", "email"),
        ("Time zone", "time_zone"),
    ]
    .into_iter()
    .filter(|(_, field)| !profile[*field].is_null())
    .map(|(label, field)| Field::SingleLine(label, display_field(&profile, field)))
    .collect::<Vec<_>>();
    if let Some(addresses) = profile["email_change"]["links_sent"].as_array() {
        let addresses: Vec<_> = addresses.iter().filter_map(Value::as_str).collect();
        values.push(Field::SingleLine("Links sent to", addresses.join(", ")));
    }
    Outcome::new(profile, Fields::builder().values(values).build())
}

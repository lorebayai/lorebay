use reqwest::Method;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::addressing;
use crate::agent_shell;
use crate::args::ProfileCommand;
use crate::constants::{
    CLI_CREDENTIALS, CLI_TIMEOUT, CODE, CONNECTION_EXIT, PROFILE_GROUP, PROFILE_SURFACE,
};
use crate::credentials::{Credential, FollowPhase, Session, SignIn, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{Field, Fields, Outcome};

use super::display_field;

pub(super) async fn run(command: ProfileCommand, store: &Store) -> Result<Outcome> {
    match command {
        ProfileCommand::Change {
            name,
            username,
            time_zone,
        } => change(store, name, username, time_zone).await,
        ProfileCommand::Show => show(store).await,
    }
}

const PROFILE_PATH: &str = "/v1/me/profile";
const RENAME_UNCERTAIN: &str = "Your username may have changed. Run the same command again.";

async fn show(store: &Store) -> Result<Outcome> {
    let session = addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE)?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP).await;
    }
    let profile = Http::new()?
        .authorized(&session, Method::GET, PROFILE_PATH, None)
        .await?;
    Ok(profile_outcome(profile))
}

async fn change(
    store: &Store,
    name: Option<String>,
    username: Option<String>,
    time_zone: Option<String>,
) -> Result<Outcome> {
    let mut session =
        addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE)?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP).await;
    }
    let http = Http::new()?;
    let renaming = username.is_some();
    let request = change_request(name, username, time_zone);
    let account_id = if renaming {
        Some(prepare_rename(&http, &mut session).await?)
    } else {
        None
    };
    let result = http
        .authorized(&session, Method::PATCH, PROFILE_PATH, Some(&request))
        .await;
    let profile = match result {
        Ok(profile) => profile,
        Err(error) if renaming && uncertain_rename(&error) => {
            return Err(error.context(RENAME_UNCERTAIN));
        }
        Err(error) => return Err(error),
    };
    if let Some(account_id) = account_id {
        finish_rename(&session, account_id, &profile).await?;
    }
    Ok(profile_outcome(profile))
}

async fn prepare_rename(http: &Http, session: &mut Session) -> Result<Uuid> {
    let current = http
        .authorized(session, Method::GET, PROFILE_PATH, None)
        .await?;
    let account_id = parse_account_id(&current)?;
    let current_username = parse_username(&current)?;
    let Credential::Person(sign_in) = &session.sign_in.credential else {
        return Err(Failure::login_required());
    };
    if let Some(kept) = session
        .store
        .follow_username(sign_in, account_id, current_username, FollowPhase::Prepare)
        .await
        .map_err(|error| error.context("Nothing was sent to the server."))?
    {
        session.sign_in = SignIn::from(kept);
    }
    Ok(account_id)
}

async fn finish_rename(session: &Session, account_id: Uuid, profile: &Value) -> Result<()> {
    let returned_username =
        parse_username(profile).map_err(|error| error.context(RENAME_UNCERTAIN))?;
    let Credential::Person(sign_in) = &session.sign_in.credential else {
        return Err(Failure::login_required());
    };
    session
        .store
        .follow_username(sign_in, account_id, returned_username, FollowPhase::Finish)
        .await
        .map_err(|error| error.context(RENAME_UNCERTAIN))?;
    Ok(())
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

fn parse_account_id(profile: &Value) -> Result<Uuid> {
    profile["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)
}

fn parse_username(profile: &Value) -> Result<&str> {
    profile["username"]
        .as_str()
        .filter(|name| !name.is_empty())
        .ok_or_else(invalid_response)
}

fn uncertain_rename(error: &Failure) -> bool {
    error.exit_code() == CONNECTION_EXIT
        || matches!(
            error.body()[CODE].as_str(),
            Some(CLI_CREDENTIALS | CLI_TIMEOUT)
        )
}

fn profile_outcome(profile: Value) -> Outcome {
    let values = [
        ("Name", "name"),
        ("Username", "username"),
        ("Email", "email"),
        ("Time zone", "time_zone"),
    ]
    .into_iter()
    .filter(|(_, field)| !profile[*field].is_null())
    .map(|(label, field)| Field::SingleLine(label, display_field(&profile, field)))
    .collect::<Vec<_>>();
    Outcome::new(profile, Fields::builder().values(values).build())
}

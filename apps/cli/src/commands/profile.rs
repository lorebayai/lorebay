use reqwest::Method;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::addressing;
use crate::agent_shell;
use crate::args::ProfileCommand;
use crate::constants::{
    CALLER_BROWSER_ONLY, CLI_CREDENTIALS, CLI_TIMEOUT, CODE, CONNECTION_EXIT, PROFILE_GROUP,
    PROFILE_SURFACE,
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
    let session = addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE)?;
    if let Some(agent) = &store.agent {
        let page = Some(PROFILE_WEB_PAGE);
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP, page).await;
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
    email: Option<String>,
) -> Result<Outcome> {
    let mut session =
        addressing::resolve_sign_in_for_surface(store, PROFILE_GROUP, PROFILE_SURFACE)?;
    if let Some(agent) = &store.agent {
        let page = Some(PROFILE_WEB_PAGE);
        return agent_shell::refuse_person_only(store, agent, PROFILE_GROUP, page).await;
    }
    let http = Http::new()?;
    let others = name.is_some() || username.is_some() || time_zone.is_some();
    let request = change_request(name, username, time_zone);
    let Some(email) = email else {
        let profile = change_fields(&http, &mut session, &request).await?;
        return Ok(profile_outcome(profile));
    };
    if others {
        change_fields(&http, &mut session, &request).await?;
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

async fn change_fields(http: &Http, session: &mut Session, request: &Value) -> Result<Value> {
    let renaming = request.get("username").is_some();
    let account_id = if renaming {
        Some(prepare_rename(http, session).await?)
    } else {
        None
    };
    let result = http
        .authorized(session, Method::PATCH, PROFILE_PATH, Some(request))
        .await;
    let profile = match result {
        Ok(profile) => profile,
        Err(error) if renaming && uncertain_rename(&error) => {
            return Err(error.context(RENAME_UNCERTAIN));
        }
        Err(error) => return Err(error),
    };
    if let Some(account_id) = account_id {
        finish_rename(session, account_id, &profile).await?;
    }
    Ok(profile)
}

async fn prepare_rename(http: &Http, session: &mut Session) -> Result<Uuid> {
    let current = http
        .authorized(session, Method::GET, PROFILE_PATH, None)
        .await?;
    let account_id = parse_account_id(&current)?;
    let current_username = parse_username(&current)?;
    follow(session, account_id, current_username, FollowPhase::Prepare).await?;
    Ok(account_id)
}

async fn finish_rename(session: &mut Session, account_id: Uuid, profile: &Value) -> Result<()> {
    let returned_username =
        parse_username(profile).map_err(|error| error.context(RENAME_UNCERTAIN))?;
    follow(session, account_id, returned_username, FollowPhase::Finish).await
}

async fn follow(session: &mut Session, id: Uuid, name: &str, phase: FollowPhase) -> Result<()> {
    let Credential::Person(sign_in) = &session.sign_in.credential else {
        return Err(Failure::login_required());
    };
    let context = match phase {
        FollowPhase::Finish => RENAME_UNCERTAIN,
        FollowPhase::Prepare => "Nothing was sent to the server.",
    };
    if let Some(kept) = session
        .store
        .follow_username(sign_in, id, name, phase)
        .await
        .map_err(|error| error.context(context))?
    {
        session.sign_in = SignIn::from(kept);
    }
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

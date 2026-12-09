use std::net::IpAddr;
use uuid::Uuid;

use lorebay_core::TenantError;
use lorebay_database::Database;
use lorebay_types::{Secret, now_millis, sha256_hex};
use sea_orm::{ConnectionTrait, DatabaseConnection, Set};
use serde::Deserialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use super::access::{AccessError, PersonCaller, active_linked_person, lock_account_link};
use super::caller::{PersonCallerError, VerifiedCaller};
use super::{primary_key, random_id};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::oauth_code::ActiveModel;
use crate::repository::OAuthClientRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::oauth_code::OauthCodeRepository;

pub(crate) const CLI_CLIENT_ID: &str = "lorebay-cli";

#[derive(Clone, Debug)]
pub(crate) enum AgentNameConflict {
    Reject,
    Replace,
}

#[derive(Clone, Debug)]
pub(crate) enum AuthorizationDecision {
    Approve {
        agent_name: Option<String>,
        conflict: AgentNameConflict,
    },
    Decline,
}

#[derive(Debug, Error)]
pub(crate) enum AuthorizationError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("Agent name is already taken")]
    AgentNameTaken,
    #[error("Agent name must be at most {AGENT_NAME_MAX_CHARACTERS} characters.")]
    AgentNameTooLong,
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid authorization parameter")]
    InvalidParameter(&'static str),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

impl From<AccessError> for AuthorizationError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Internal(error) => Self::Internal(error),
            AccessError::Tenant(error) => Self::Tenant(error),
            AccessError::Unauthorized => Self::Unauthorized,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizationInput {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub state: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizationDetails {
    pub client_name: String,
    pub redirect_host: String,
    pub default_agent_name: Option<String>,
    pub oauth_client_id: Option<Uuid>,
}

pub(crate) async fn read_authorization_request(
    database: &DatabaseConnection,
    caller: &VerifiedCaller,
    input: &AuthorizationInput,
) -> Result<AuthorizationDetails, AuthorizationError> {
    caller.person()?;
    client_details(database, input).await
}

pub(crate) async fn decide_authorization(
    database: &Database,
    caller: &VerifiedCaller,
    input: AuthorizationInput,
    decision: AuthorizationDecision,
    issuer: &str,
) -> Result<Secret<String>, AuthorizationError> {
    let caller = caller.person()?;
    let transaction = database.begin_write().await?;
    let link = lock_account_link(
        &transaction,
        require_stored_id(&caller.account_id)?,
        &caller.tenant_id,
    )
    .await?;
    if input.client_id != CLI_CLIENT_ID {
        OAuthClientRepository::new(&transaction)
            .lock_client_id(&input.client_id)
            .await?;
    }
    let details = client_details(&transaction, &input).await?;
    let response = match decision {
        AuthorizationDecision::Approve {
            agent_name,
            conflict,
        } => {
            active_linked_person(&transaction, &caller.tenant_id, link)
                .await?
                .ok_or(AuthorizationError::Unauthorized)?;
            let oauth_client_id = details.oauth_client_id;
            let agent_name = chosen_agent_name(details, agent_name)?;
            let code = issue_code(
                &transaction,
                caller,
                &input,
                (agent_name, oauth_client_id),
                conflict,
            )
            .await?;
            ("code", code)
        }
        AuthorizationDecision::Decline => ("error", Secret::from("access_denied".to_owned())),
    };
    let redirect = redirect_url(&input, issuer, response)?;
    database.commit_write(transaction).await?;
    Ok(redirect)
}

pub(crate) fn validate_agent_name(name: &str) -> Result<(), AuthorizationError> {
    if name.trim().is_empty() || matches!(name, "." | "..") {
        return Err(AuthorizationError::InvalidParameter("agent_name"));
    }
    if name.chars().count() > AGENT_NAME_MAX_CHARACTERS {
        return Err(AuthorizationError::AgentNameTooLong);
    }
    Ok(())
}

const AGENT_NAME_MAX_CHARACTERS: usize = 100;
const CODE_LIFETIME_MILLIS: i64 = 300_000;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RegisteredRedirects {
    redirect_uris: Vec<String>,
}

async fn issue_code<C: ConnectionTrait>(
    connection: &C,
    caller: &PersonCaller,
    input: &AuthorizationInput,
    agent: (Option<String>, Option<Uuid>),
    conflict: AgentNameConflict,
) -> Result<Secret<String>, AuthorizationError> {
    let (agent_name, oauth_client_id) = agent;
    let caller_tenant = require_stored_id(&caller.tenant_id)?;
    let existing = if let Some(name) = &agent_name {
        AgentSignInRepository::builder()
            .connection(connection)
            .build()
            .by_account_and_name(&caller.account_id, name)
            .await?
    } else {
        None
    };
    let replaces_sign_in_id = match (existing, conflict) {
        (Some(sign_in), _) if sign_in.tenant_id != caller_tenant => {
            return Err(AuthorizationError::AgentNameTaken);
        }
        (Some(_), AgentNameConflict::Reject) => return Err(AuthorizationError::AgentNameTaken),
        (existing, _) => existing.map(|sign_in| sign_in.id),
    };
    let code = Secret::from(random_id().map_err(anyhow::Error::from)?);
    let now = now_millis().map_err(anyhow::Error::from)?;
    let model = ActiveModel {
        id: Set(primary_key()),
        code_hash: Set(sha256_hex(code.expose())),
        account_id: Set(require_stored_id(&caller.account_id)?),
        tenant_id: Set(caller_tenant),
        oauth_client_id: Set(oauth_client_id),
        redirect_uri: Set(input.redirect_uri.clone()),
        code_challenge: Set(input.code_challenge.clone()),
        agent_name: Set(agent_name),
        replaces_sign_in_id: Set(replaces_sign_in_id),
        created_at: Set(stored_time(now)?),
        expires_at: Set(stored_time(now + CODE_LIFETIME_MILLIS)?),
        exchanged_at: Set(None),
        agent_sign_in_id: Set(None),
        person_sign_in_id: Set(None),
    };
    OauthCodeRepository::builder()
        .connection(connection)
        .build()
        .insert(model)
        .await?;
    Ok(code)
}

async fn client_details<C: ConnectionTrait>(
    connection: &C,
    input: &AuthorizationInput,
) -> Result<AuthorizationDetails, AuthorizationError> {
    let redirect = Url::parse(&input.redirect_uri)
        .map_err(|_| AuthorizationError::InvalidParameter("redirect_uri"))?;
    let (name, oauth_client_id) = if input.client_id == CLI_CLIENT_ID {
        if !loopback_redirect(&redirect) {
            return Err(AuthorizationError::InvalidParameter("redirect_uri"));
        }
        (None, None)
    } else {
        let client = OAuthClientRepository::new(connection)
            .by_client_id(&input.client_id)
            .await?
            .ok_or(AuthorizationError::InvalidParameter("client_id"))?;
        let metadata: RegisteredRedirects =
            serde_json::from_str(&client.metadata).map_err(anyhow::Error::from)?;
        if !metadata
            .redirect_uris
            .iter()
            .any(|registered| redirect_matches(registered, &input.redirect_uri))
        {
            return Err(AuthorizationError::InvalidParameter("redirect_uri"));
        }
        (Some(client.client_name), Some(client.id))
    };
    Ok(AuthorizationDetails::builder()
        .client_name(name.clone().unwrap_or_else(|| "lorebay CLI".to_owned()))
        .redirect_host(redirect.host_str().unwrap_or_default())
        .default_agent_name(name)
        .oauth_client_id(oauth_client_id)
        .build())
}

fn loopback_redirect(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    loopback
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn redirect_matches(registered: &str, requested: &str) -> bool {
    if registered == requested {
        return true;
    }
    match (loopback_parts(registered), loopback_parts(requested)) {
        (Some(registered), Some(requested)) => registered == requested,
        _ => false,
    }
}

fn loopback_parts(uri: &str) -> Option<(&str, &str, &str)> {
    let (scheme, tail) = uri.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let end = tail.find(['/', '?', '#']).unwrap_or(tail.len());
    let (authority, suffix) = tail.split_at(end);
    let host_end = if authority.starts_with('[') {
        authority.find(']')? + 1
    } else {
        authority.find(':').unwrap_or(authority.len())
    };
    let (host, port) = authority.split_at(host_end);
    let literal = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if !literal.parse::<IpAddr>().ok()?.is_loopback() {
        return None;
    }
    if !port.is_empty() {
        port.strip_prefix(':')?.parse::<u16>().ok()?;
    }
    Some((scheme, host, suffix))
}

fn chosen_agent_name(
    details: AuthorizationDetails,
    name: Option<String>,
) -> Result<Option<String>, AuthorizationError> {
    match (details.default_agent_name, name) {
        (None, None) => Ok(None),
        (Some(default), name) => {
            let name = name.unwrap_or(default);
            validate_agent_name(&name)?;
            Ok(Some(name))
        }
        (None, Some(_)) => Err(AuthorizationError::InvalidParameter("agent_name")),
    }
}

fn redirect_url(
    input: &AuthorizationInput,
    issuer: &str,
    response: (&str, Secret<String>),
) -> Result<Secret<String>, AuthorizationError> {
    let mut redirect = Url::parse(&input.redirect_uri)
        .map_err(|_| AuthorizationError::InvalidParameter("redirect_uri"))?;
    let query: Vec<_> = redirect
        .query_pairs()
        .filter(|(key, _)| !matches!(key.as_ref(), "code" | "error" | "state" | "iss"))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    redirect.set_query(None);
    let mut parameters = redirect.query_pairs_mut();
    parameters.extend_pairs(query);
    parameters.append_pair(response.0, response.1.expose());
    if let Some(state) = &input.state {
        parameters.append_pair("state", state);
    }
    parameters.append_pair("iss", issuer.trim_end_matches('/'));
    drop(parameters);
    Ok(Secret::from(String::from(redirect)))
}

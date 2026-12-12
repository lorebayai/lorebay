use std::net::IpAddr;
use std::slice;
use uuid::Uuid;

use lorebay_core::{Person, Tenant, TenantError, VendorMark, tenants_by_id};
use lorebay_types::{Secret, now_millis, sha256_hex};
use sea_orm::{ActiveEnum as _, ConnectionTrait, DatabaseTransaction, Set, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::Url;

use super::access::{
    AccessError, PersonCaller, active_linked_person, linked_person, lock_account_link,
};
use super::caller::{PersonCallerError, VerifiedCaller};
use super::oauth_client::RegisteredClientMetadata;
use super::resource::{ResourceError, resolve_resource};
use super::{primary_key, random_id};
use crate::AuthState;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::oauth_code::ActiveModel;
use crate::repository::OAuthClientRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, PostsSetBy};
use crate::repository::oauth_code::OauthCodeRepository;

pub(crate) const CLI_CLIENT_ID: &str = "lorebay-cli";

#[derive(Clone, Debug)]
pub(crate) enum AuthorizationDecision {
    Approve,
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
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error("Sign-in request was not found")]
    NotFound,
    #[error("Choose whether this agent posts.")]
    PostsRequired,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

impl From<ResourceError> for AuthorizationError {
    fn from(error: ResourceError) -> Self {
        match error {
            ResourceError::Database(error) => Self::Database(error),
            ResourceError::Internal(error) => Self::Internal(error),
            ResourceError::InvalidTarget => Self::InvalidTarget,
        }
    }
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
    pub resource: Option<String>,
    #[builder(default = None)]
    pub expected_tenant: Option<String>,
    #[builder(default = None)]
    pub posts: Option<bool>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizationDetails {
    pub client_name: String,
    pub oauth_client_id: Uuid,
    pub software_id: Option<String>,
    pub software_version: Option<String>,
    pub vendor: VendorMark,
    pub posts: Option<bool>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignInRequestDetails {
    pub authorization: AuthorizationDetails,
    pub person: Person,
    pub tenant: Tenant,
}

pub(crate) async fn read_sign_in_request(
    state: &AuthState,
    caller: &VerifiedCaller,
    input: &AuthorizationInput,
) -> Result<SignInRequestDetails, AuthorizationError> {
    let caller = caller.person()?;
    let transaction = state.database.connection().begin().await?;
    let (tenant_id, person) =
        resolve_authorized_tenant(state, &transaction, caller, input.resource.as_deref()).await?;
    let tenant = tenants_by_id(&transaction, slice::from_ref(&tenant_id))
        .await?
        .remove(&tenant_id)
        .ok_or(AuthorizationError::InvalidTarget)?;
    let authorization = client_details(&transaction, input).await?;
    transaction.commit().await?;
    Ok(SignInRequestDetails::builder()
        .authorization(authorization)
        .person(person)
        .tenant(tenant)
        .build())
}

pub(crate) async fn decide_authorization(
    state: &AuthState,
    caller: &VerifiedCaller,
    input: AuthorizationInput,
    decision: AuthorizationDecision,
) -> Result<Secret<String>, AuthorizationError> {
    let caller = caller.person()?;
    let read = state.database.connection().begin().await?;
    let (tenant_id, _) =
        resolve_authorized_tenant(state, &read, caller, input.resource.as_deref()).await?;
    read.commit().await?;
    if input
        .expected_tenant
        .as_ref()
        .is_some_and(|expected| expected != &tenant_id)
    {
        return Err(AuthorizationError::NotFound);
    }
    let transaction = state.database.begin_write().await?;
    let link = lock_account_link(
        &transaction,
        require_stored_id(&caller.account_id)?,
        &tenant_id,
    )
    .await?;
    OAuthClientRepository::new(&transaction)
        .lock_client_id(&input.client_id)
        .await?;
    let details = client_details(&transaction, &input).await?;
    let response = match decision {
        AuthorizationDecision::Approve => {
            active_linked_person(&transaction, &tenant_id, link)
                .await?
                .ok_or(AuthorizationError::Unauthorized)?;
            let oauth_client_id = details.oauth_client_id;
            let (posts, posts_source) = match (input.posts, details.posts) {
                (Some(posts), _) => (posts, PostsSetBy::Person),
                (None, Some(posts)) => (posts, PostsSetBy::Tool),
                (None, None) => return Err(AuthorizationError::PostsRequired),
            };
            let agent_name = chosen_agent_name(details)?;
            let target = TargetAgent::builder()
                .client_id(oauth_client_id)
                .name(agent_name)
                .tenant_id(require_stored_id(&tenant_id)?)
                .posts(posts)
                .posts_source(posts_source)
                .build();
            let code = issue_code(&transaction, &caller.account_id, &input, target).await?;
            ("code", code)
        }
        AuthorizationDecision::Decline => ("error", Secret::from("access_denied".to_owned())),
    };
    let redirect = redirect_url(&input, state.bases.api.as_str(), response)?;
    state.database.commit_write(transaction).await?;
    Ok(redirect)
}

async fn resolve_authorized_tenant(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &PersonCaller,
    resource: Option<&str>,
) -> Result<(String, Person), AuthorizationError> {
    let resource = resource.ok_or(AuthorizationError::InvalidTarget)?;
    let account_id = require_stored_id(&caller.account_id)?;
    let tenant_id = resolve_resource(transaction, &state.bases, resource).await?;
    let person = match linked_person(transaction, account_id, &tenant_id).await {
        Ok(person) => person.ok_or(AuthorizationError::InvalidTarget)?,
        Err(TenantError::NotFound) => return Err(AuthorizationError::InvalidTarget),
        Err(error) => return Err(error.into()),
    };
    Ok((tenant_id, person))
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TargetAgent {
    client_id: Uuid,
    name: String,
    tenant_id: Uuid,
    posts: bool,
    posts_source: PostsSetBy,
}

async fn issue_code<C: ConnectionTrait>(
    connection: &C,
    account_id: &str,
    input: &AuthorizationInput,
    target: TargetAgent,
) -> Result<Secret<String>, AuthorizationError> {
    let existing = AgentSignInRepository::builder()
        .connection(connection)
        .build()
        .by_account_and_name(account_id, &target.name)
        .await?;
    if existing.is_some() {
        return Err(AuthorizationError::AgentNameTaken);
    }
    let code = Secret::from(random_id().map_err(anyhow::Error::from)?);
    let now = now_millis().map_err(anyhow::Error::from)?;
    let model = ActiveModel {
        id: Set(primary_key()),
        code_hash: Set(sha256_hex(code.expose())),
        account_id: Set(require_stored_id(account_id)?),
        tenant_id: Set(target.tenant_id),
        oauth_client_id: Set(target.client_id),
        redirect_uri: Set(input.redirect_uri.clone()),
        code_challenge: Set(input.code_challenge.clone()),
        agent_name: Set(target.name),
        posts: Set(Some(target.posts)),
        posts_source: Set(Some(target.posts_source.to_value())),
        created_at: Set(stored_time(now)?),
        expires_at: Set(stored_time(now + CODE_LIFETIME_MILLIS)?),
        exchanged_at: Set(None),
        agent_sign_in_id: Set(None),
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
    Url::parse(&input.redirect_uri)
        .map_err(|_| AuthorizationError::InvalidParameter("redirect_uri"))?;
    let client = OAuthClientRepository::new(connection)
        .by_client_id(&input.client_id)
        .await?
        .ok_or(AuthorizationError::InvalidParameter("client_id"))?;
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    if !metadata
        .redirect_uris
        .iter()
        .any(|registered| redirect_matches(registered, &input.redirect_uri))
    {
        return Err(AuthorizationError::InvalidParameter("redirect_uri"));
    }
    let vendor = metadata.vendor_mark(&client.client_name);
    Ok(AuthorizationDetails::builder()
        .client_name(client.client_name)
        .oauth_client_id(client.id)
        .software_id(metadata.software_id)
        .software_version(metadata.software_version)
        .vendor(vendor)
        .posts(metadata.posts)
        .build())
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

fn chosen_agent_name(details: AuthorizationDetails) -> Result<String, AuthorizationError> {
    let name = {
        let default = details
            .client_name
            .trim()
            .chars()
            .take(AGENT_NAME_MAX_CHARACTERS)
            .collect::<String>();
        default.trim_end().to_owned()
    };
    validate_agent_name(&name)?;
    Ok(name)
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

use chrono::{DateTime, Utc};
use std::net::IpAddr;
use std::slice;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::spawn;
use uuid::Uuid;

use lorebay_core::{
    CallerError, NamespaceIdentity, OverLimit, Person, TenantError, VendorMark, check_length,
    namespace_name, tenants_by_id, tenants_by_slug,
};
use lorebay_http::{
    ApiTime, AttemptLimit, Claim, Decision, FreshRun, IdempotencyError, KeyedWrite,
    RateLimitReservation, RecordedOutcome, TransactionHit, claim_write,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Secret, sha256_hex, unix_millis};
use sea_orm::{ActiveEnum as _, ConnectionTrait, DatabaseTransaction, Set, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::Url;

use super::access::{
    AccessError, active_account_namespaces, active_linked_person, linked_person, lock_account_link,
    tenant_kind,
};
use super::account_change::read_personal_slug;
use super::caller::{PersonCallerError, VerifiedCaller};
use super::client_document::{
    AppRefusal, document_host, refresh_document_client, require_current_document, unlisted_redirect,
};
use super::oauth_client::{RegisteredClientMetadata, names_document};
use super::resource::resource_target;
use super::{primary_key, random_id};
use crate::AuthState;
use crate::domain::stored::{millis, require_stored_id, stored_time};
use crate::entity::oauth_code::ActiveModel;
use crate::messages;
use crate::rate_limit::{AGENT_SIGN_IN_START_PREFIX, record_hit};
use crate::repository::OAuthClientRepository;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, PostsSetBy};
use crate::repository::oauth_code::OauthCodeRepository;

pub(crate) const CLI_CLIENT_ID: &str = "lorebay-cli";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthorizationDecision {
    Approve,
    Decline,
}

#[derive(Debug, Error)]
pub(crate) enum AuthorizationError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error("{}", self.message().english())]
    AgentNameTooLong(OverLimit),
    #[error("This app can't connect.")]
    AppRefused {
        refusal: AppRefusal,
        host: Option<String>,
    },
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid authorization parameter")]
    InvalidParameter(&'static str),
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error("Sign-in request was not found")]
    NotFound,
    #[error("{}", self.message().english())]
    PostsFixed,
    #[error("{}", self.message().english())]
    PostsRequired,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Too many app checks")]
    TooManyAppChecks {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("Too many tool connection starts")]
    TooManyConnects {
        limit: u32,
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("Too many connected tools")]
    TooManySignIns { limit: u32, namespace: String },
    #[error("Unauthorized")]
    Unauthorized,
    /// Names the signed-in account by its email, or its username where it has none.
    #[error("{}", self.message().english())]
    WrongAccount(String),
}

impl AuthorizationError {
    /// The refusal's words for a sentence this type owns; empty for one worded elsewhere.
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AgentNameTooLong(over) => message!(
                messages,
                "auth-validation-failed-agent-name-too-long",
                actual = MessageValue::Count(i64::try_from(over.actual).unwrap_or(i64::MAX)),
                max = MessageValue::Count(i64::try_from(over.limit).unwrap_or(i64::MAX))
            ),
            Self::InvalidParameter(_) => {
                message!(messages, "auth-validation-failed-authorization-parameter")
            }
            Self::PostsFixed => message!(messages, "auth-validation-failed-posts-fixed"),
            Self::PostsRequired => message!(messages, "auth-validation-failed-posts-required"),
            Self::WrongAccount(account) => message!(
                messages,
                "sign-in-wrong-account",
                account = MessageValue::Text(account.clone())
            ),
            Self::AccountDeleted
            | Self::AccountStopped
            | Self::AppRefused { .. }
            | Self::Caller(_)
            | Self::Database(_)
            | Self::Idempotency(_)
            | Self::Internal(_)
            | Self::InvalidTarget
            | Self::NotFound
            | Self::Tenant(_)
            | Self::TooManyAppChecks { .. }
            | Self::TooManyConnects { .. }
            | Self::TooManySignIns { .. }
            | Self::Unauthorized => Message::default(),
        }
    }
}

impl From<AccessError> for AuthorizationError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentSponsorDeparted(sentence) => {
                Self::Internal(anyhow::anyhow!(sentence))
            }
            AccessError::AgentEnded { reason, .. } => {
                Self::Internal(anyhow::anyhow!("This tool connection ended: {reason}"))
            }
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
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
    /// The host of the document a document app describes itself in.
    pub document_host: Option<String>,
    /// The request's redirect address, once the client is found to list it.
    pub redirect_uri: String,
}

#[derive(Clone, Debug)]
pub(crate) enum AuthorizationTarget {
    /// Each with whether the person can only read there.
    Namespaces(Vec<(NamespaceIdentity, bool)>),
    Tenant(NamespaceIdentity),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignInRequestDetails {
    pub authorization: AuthorizationDetails,
    pub person: Person,
    pub target: AuthorizationTarget,
}

pub(crate) async fn read_sign_in_request(
    state: &AuthState,
    account_id: Uuid,
    input: &AuthorizationInput,
) -> Result<SignInRequestDetails, AuthorizationError> {
    if names_document(&input.client_id) {
        refresh_document_client(state, account_id, &input.client_id).await?;
    }
    let transaction = state.database.connection().begin().await?;
    let (target, person) = match input.resource.as_deref() {
        Some(resource) => {
            let (tenant_id, person) =
                resolve_authorized_tenant(state, &transaction, account_id, Some(resource)).await?;
            let tenant = tenants_by_id(&transaction, slice::from_ref(&tenant_id))
                .await?
                .remove(&tenant_id)
                .ok_or(AuthorizationError::NotFound)?;
            let kind = tenant_kind(&transaction, &tenant_id).await?;
            let tenant = NamespaceIdentity::new(kind, tenant);
            (AuthorizationTarget::Tenant(tenant), person)
        }
        None => {
            let namespaces = active_account_namespaces(&transaction, account_id).await?;
            let personal = namespaces.first().ok_or(AuthorizationError::NotFound)?;
            let person = linked_person(&transaction, account_id, &personal.tenant.id)
                .await?
                .ok_or(AuthorizationError::NotFound)?;
            let tenants = namespaces
                .into_iter()
                .map(|namespace| {
                    let identity = NamespaceIdentity::new(namespace.kind, namespace.tenant);
                    (identity, namespace.reads_only)
                })
                .collect();
            (AuthorizationTarget::Namespaces(tenants), person)
        }
    };
    let authorization = client_details(state, &transaction, input).await?;
    transaction.commit().await?;
    Ok(SignInRequestDetails::builder()
        .authorization(authorization)
        .person(person)
        .target(target)
        .build())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizationOutcome {
    pub decision: AuthorizationDecision,
    #[builder(default = None)]
    pub redirect: Option<Secret<String>>,
}

pub(crate) async fn decide_authorization(
    state: &AuthState,
    caller: &VerifiedCaller,
    input: AuthorizationInput,
    decision: AuthorizationDecision,
    keyed: Option<&KeyedWrite>,
) -> Result<AuthorizationOutcome, AuthorizationError> {
    let caller = caller.person()?;
    let account_id = require_stored_id(&caller.account_id)?;
    let tenant_id = if let Some(resource) = input.resource.as_deref() {
        let read = state.database.connection().begin().await?;
        let (tenant_id, _) =
            resolve_authorized_tenant(state, &read, account_id, Some(resource)).await?;
        read.commit().await?;
        if input
            .expected_tenant
            .as_ref()
            .is_some_and(|expected| expected != &tenant_id)
        {
            return Err(AuthorizationError::NotFound);
        }
        tenant_id
    } else {
        input
            .expected_tenant
            .clone()
            .ok_or(AuthorizationError::InvalidTarget)?
    };
    let transaction = state.database.begin_write().await?;
    let outcome = run_authorization_write(
        state,
        &transaction,
        (&caller.account_id, account_id, &tenant_id),
        &input,
        (decision, keyed),
    )
    .await;
    match outcome {
        Ok((result, reservation)) => {
            commit_authorization_write(state, transaction, reservation).await?;
            Ok(result)
        }
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

/// Whether the client lists the redirect address; a loopback address may use any port.
pub(crate) fn lists_redirect(metadata: &RegisteredClientMetadata, requested: &str) -> bool {
    metadata
        .redirect_uris
        .iter()
        .any(|registered| redirect_matches(registered, requested))
}

async fn commit_authorization_write(
    state: &AuthState,
    transaction: DatabaseTransaction,
    reservation: Option<RateLimitReservation>,
) -> Result<(), AuthorizationError> {
    let Some(reservation) = reservation else {
        return Ok(state.database.commit_write(transaction).await?);
    };
    let database = state.database.clone();
    let rate_limits = Arc::clone(&state.identity.rate_limits);
    // Commit and release share one spawned task so dropping the request future cannot leak a debit.
    let commit = spawn(async move {
        let outcome = database.commit_write(transaction).await;
        if outcome.is_err() {
            let _ = rate_limits.release_reservation(reservation).await;
        }
        outcome
    })
    .await
    .map_err(|error| AuthorizationError::Internal(error.into()))?;
    Ok(commit?)
}

async fn require_locked_linked_person(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    tenant_id: &str,
) -> Result<(), AuthorizationError> {
    let link = lock_account_link(transaction, account_id, tenant_id).await?;
    active_linked_person(transaction, tenant_id, link)
        .await?
        .ok_or(AuthorizationError::Unauthorized)?;
    Ok(())
}

async fn run_authorization_write(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account, account_id, tenant_id): (&str, Uuid, &str),
    input: &AuthorizationInput,
    (decision, keyed): (AuthorizationDecision, Option<&KeyedWrite>),
) -> Result<(AuthorizationOutcome, Option<RateLimitReservation>), AuthorizationError> {
    let run = match claim_authorization_write(transaction, keyed).await? {
        AuthorizationClaim::Recorded(decision) => {
            require_locked_linked_person(transaction, account_id, tenant_id).await?;
            return Ok((
                AuthorizationOutcome::builder().decision(decision).build(),
                None,
            ));
        }
        AuthorizationClaim::Fresh(run) => run,
    };
    require_locked_linked_person(transaction, account_id, tenant_id).await?;
    let details = decided_client(state, transaction, input, decision).await?;
    let (status, response) = match decision {
        AuthorizationDecision::Approve => {
            let target =
                approve_target(state, transaction, (account_id, tenant_id), input, details).await?;
            let code = issue_code(
                transaction,
                account,
                input,
                target,
                (
                    unix_millis(state.clock.now()).map_err(anyhow::Error::from)?,
                    state.settings.authorization_code,
                ),
            )
            .await?;
            (201_u16, ("code", code))
        }
        AuthorizationDecision::Decline => {
            (200_u16, ("error", Secret::from("access_denied".to_owned())))
        }
    };
    let redirect = redirect_url(input, state.bases.api.as_str(), response)?;
    if let Some(run) = run {
        let outcome = RecordedOutcome {
            status,
            result_ids: Vec::new(),
            erasure_entry_id: None,
        };
        run.record(transaction, &outcome).await?;
    }
    let reservation = if decision == AuthorizationDecision::Approve {
        charge_sign_in_start(state, transaction, account).await?
    } else {
        None
    };
    Ok((
        AuthorizationOutcome::builder()
            .decision(decision)
            .redirect(Some(redirect))
            .build(),
        reservation,
    ))
}

async fn decided_client(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: &AuthorizationInput,
    decision: AuthorizationDecision,
) -> Result<AuthorizationDetails, AuthorizationError> {
    if names_document(&input.client_id) && !state.config.client_metadata_documents {
        return Err(AuthorizationError::NotFound);
    }
    OAuthClientRepository::new(transaction)
        .lock_client_id(&input.client_id)
        .await?;
    let details = client_details(state, transaction, input).await;
    // Cancels have no limit, so one must not tell why the server can't use an app's document.
    match (decision, details) {
        (AuthorizationDecision::Decline, Err(AuthorizationError::AppRefused { .. })) => {
            Err(AuthorizationError::NotFound)
        }
        (_, details) => details,
    }
}

enum AuthorizationClaim {
    Fresh(Option<FreshRun>),
    Recorded(AuthorizationDecision),
}

async fn claim_authorization_write(
    transaction: &DatabaseTransaction,
    keyed: Option<&KeyedWrite>,
) -> Result<AuthorizationClaim, AuthorizationError> {
    let Some(write) = keyed else {
        return Ok(AuthorizationClaim::Fresh(None));
    };
    match claim_write(transaction, write).await? {
        Claim::Fresh(run) => Ok(AuthorizationClaim::Fresh(Some(run))),
        Claim::Recorded(outcome) => {
            let decision = match outcome.status {
                201 => AuthorizationDecision::Approve,
                200 => AuthorizationDecision::Decline,
                other => {
                    return Err(AuthorizationError::Internal(anyhow::anyhow!(
                        "invalid recorded authorization status {other}"
                    )));
                }
            };
            Ok(AuthorizationClaim::Recorded(decision))
        }
    }
}

async fn approve_target(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account_id, tenant_id): (Uuid, &str),
    input: &AuthorizationInput,
    details: AuthorizationDetails,
) -> Result<TargetAgent, AuthorizationError> {
    let (posts, posts_source) = match (details.posts, input.posts) {
        (Some(settled), Some(chosen)) if settled != chosen => {
            return Err(AuthorizationError::PostsFixed);
        }
        (Some(settled), _) => (settled, PostsSetBy::Tool),
        (None, Some(chosen)) => (chosen, PostsSetBy::Person),
        (None, None) => return Err(AuthorizationError::PostsRequired),
    };
    let tenant_uuid = require_stored_id(tenant_id)?;
    check_sign_in_cap(state, transaction, (account_id, tenant_id)).await?;
    Ok(TargetAgent::builder()
        .client_id(details.oauth_client_id)
        .tenant_id(tenant_uuid)
        .posts(posts)
        .posts_source(posts_source)
        .build())
}

/// Refuses one more sign-in once the account holds its limit of unended ones in the tenant.
pub(super) async fn check_sign_in_cap(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account_id, tenant_id): (Uuid, &str),
) -> Result<(), AuthorizationError> {
    let live_count = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .count_non_ended_for_account_tenant(account_id, require_stored_id(tenant_id)?)
        .await?;
    if live_count < u64::from(state.settings.agent_sign_in_limit) {
        return Ok(());
    }
    let tenant = tenants_by_id(transaction, slice::from_ref(&tenant_id.to_owned()))
        .await?
        .remove(tenant_id)
        .ok_or(AuthorizationError::InvalidTarget)?;
    let kind = tenant_kind(transaction, tenant_id).await?;
    Err(AuthorizationError::TooManySignIns {
        limit: state.settings.agent_sign_in_limit,
        namespace: namespace_name(kind, tenant.name).name,
    })
}

const SIGN_IN_RATE_WINDOW: Duration = Duration::from_secs(3600);

pub(super) async fn charge_sign_in_start(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: &str,
) -> Result<Option<RateLimitReservation>, AuthorizationError> {
    let key = state
        .identity
        .hash_key
        .limiter_key(AGENT_SIGN_IN_START_PREFIX, account);
    let limit = AttemptLimit::builder()
        .attempts(state.settings.agent_sign_in_rate_limit)
        .build();
    let hit = match state.identity.rate_limits.hit_in_transaction(
        transaction,
        key.as_str(),
        SIGN_IN_RATE_WINDOW,
        &limit,
    ) {
        Some(future) => {
            let answer = future.await;
            record_hit(&key, answer.as_ref().map(|hit| &hit.decision));
            answer?
        }
        None => {
            let answer = state
                .identity
                .rate_limits
                .hit(key.as_str(), SIGN_IN_RATE_WINDOW, &limit)
                .await;
            record_hit(&key, answer.as_ref());
            TransactionHit::builder().decision(answer?).build()
        }
    };
    if let Decision::Limited { retry_after } = hit.decision {
        if let Some(reservation) = hit.reservation {
            let _ = state
                .identity
                .rate_limits
                .release_reservation(reservation)
                .await;
        }
        let retry_at = ApiTime(DateTime::<Utc>::from(state.clock.now() + retry_after));
        return Err(AuthorizationError::TooManyConnects {
            limit: state.settings.agent_sign_in_rate_limit.get(),
            retry_after,
            retry_at,
        });
    }
    Ok(hit.reservation)
}

async fn resolve_authorized_tenant(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    resource: Option<&str>,
) -> Result<(String, Person), AuthorizationError> {
    let resource = resource.ok_or(AuthorizationError::InvalidTarget)?;
    let target =
        resource_target(&state.bases, resource).ok_or(AuthorizationError::InvalidTarget)?;
    // Another's address and an unknown one get the same answer.
    let Some(namespace) = active_account_namespaces(transaction, account_id)
        .await?
        .into_iter()
        .find(|namespace| namespace.tenant.id == target.id)
    else {
        return Err(wrong_account(transaction, account_id).await?);
    };
    let named = tenants_by_slug(transaction, slice::from_ref(&target.slug))
        .await?
        .remove(&target.slug);
    if named
        .as_ref()
        .is_none_or(|tenant| tenant.id != namespace.tenant.id)
    {
        return Err(AuthorizationError::NotFound);
    }
    let person = linked_person(transaction, account_id, &namespace.tenant.id)
        .await?
        .ok_or(AuthorizationError::NotFound)?;
    Ok((namespace.tenant.id, person))
}

pub(crate) async fn wrong_account(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<AuthorizationError, AuthorizationError> {
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(AuthorizationError::Unauthorized)?;
    let name = match account.email {
        Some(email) => email,
        None => read_personal_slug(transaction, account.namespace_tenant_id).await?,
    };
    Ok(AuthorizationError::WrongAccount(name))
}

/// Refuses a resource outside the account, for a decision sent to a namespace the account can't read.
pub(crate) async fn check_resource_account(
    state: &AuthState,
    account_id: Uuid,
    resource: &str,
) -> Result<(), AuthorizationError> {
    let transaction = state.database.connection().begin().await?;
    resolve_authorized_tenant(state, &transaction, account_id, Some(resource)).await?;
    transaction.commit().await?;
    Ok(())
}

pub(crate) fn validate_agent_name_form(name: &str) -> Result<(), AuthorizationError> {
    if name.trim().is_empty() || matches!(name, "." | "..") {
        return Err(AuthorizationError::InvalidParameter("agent_name"));
    }
    Ok(())
}

pub(crate) fn validate_agent_name(name: &str, limit: usize) -> Result<(), AuthorizationError> {
    validate_agent_name_form(name)?;
    check_length(name, limit).map_err(AuthorizationError::AgentNameTooLong)?;
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TargetAgent {
    client_id: Uuid,
    tenant_id: Uuid,
    posts: bool,
    posts_source: PostsSetBy,
}

async fn issue_code<C: ConnectionTrait>(
    connection: &C,
    account_id: &str,
    input: &AuthorizationInput,
    target: TargetAgent,
    (now, lifetime): (i64, Duration),
) -> Result<Secret<String>, AuthorizationError> {
    let code = Secret::from(random_id().map_err(anyhow::Error::from)?);
    let model = ActiveModel {
        id: Set(primary_key()),
        code_hash: Set(sha256_hex(code.expose())),
        account_id: Set(require_stored_id(account_id)?),
        tenant_id: Set(target.tenant_id),
        oauth_client_id: Set(target.client_id),
        redirect_uri: Set(input.redirect_uri.clone()),
        code_challenge: Set(input.code_challenge.clone()),
        posts: Set(Some(target.posts)),
        posts_source: Set(Some(target.posts_source.to_value())),
        created_at: Set(stored_time(now)?),
        expires_at: Set(stored_time(now + millis(lifetime))?),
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
    state: &AuthState,
    connection: &C,
    input: &AuthorizationInput,
) -> Result<AuthorizationDetails, AuthorizationError> {
    Url::parse(&input.redirect_uri)
        .map_err(|_| AuthorizationError::InvalidParameter("redirect_uri"))?;
    let client = OAuthClientRepository::new(connection)
        .by_client_id(&input.client_id)
        .await?
        .ok_or_else(|| {
            if names_document(&input.client_id) {
                AuthorizationError::NotFound
            } else {
                AuthorizationError::InvalidParameter("client_id")
            }
        })?;
    require_current_document(state, &client)?;
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    if !lists_redirect(&metadata, &input.redirect_uri) {
        return Err(unlisted_redirect(&client));
    }
    let vendor = metadata.vendor_mark(&client);
    let posts = metadata.settled_posts(vendor.strength);
    let document_host = document_host(&client);
    Ok(AuthorizationDetails::builder()
        .client_name(client.client_name)
        .oauth_client_id(client.id)
        .software_id(metadata.software_id)
        .software_version(metadata.software_version)
        .vendor(vendor)
        .posts(posts)
        .document_host(document_host)
        .redirect_uri(input.redirect_uri.clone())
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
    // Native tools also register `localhost`, and pick a free port each time they return.
    if literal != "localhost" && !literal.parse::<IpAddr>().ok()?.is_loopback() {
        return None;
    }
    if !port.is_empty() {
        port.strip_prefix(':')?.parse::<u16>().ok()?;
    }
    Some((scheme, host, suffix))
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

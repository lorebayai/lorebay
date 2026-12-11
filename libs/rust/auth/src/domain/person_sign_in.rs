use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::IpAddr;
use std::num::{NonZeroU32, NonZeroUsize};
use std::slice::from_ref;
use std::sync::Arc;
use std::thread::available_parallelism;
use std::time::Duration;
use uuid::Uuid;

use anyhow::Context;
use lorebay_config::SectionsError;
use lorebay_core::{Person, TenantError};
use lorebay_database::Database;
use lorebay_http::{ApiTime, RateLimitStore, address_key};
use lorebay_storage::KeyProvider;
use lorebay_types::{Clock, Parts, Secret, sha256_hex, unix_millis};
use sea_orm::sea_query::{Expr, Query, UnionType};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, Set, TransactionTrait};
use thiserror::Error;
use tokio::spawn;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use typed_builder::TypedBuilder;
use url::Url;

use super::access::{
    AccessError, PersonCaller, PersonSignIn, account_has_active_person, active_linked_person,
    linked_caller_person, linked_person, lock_account_link, tenant_kind,
};
use super::account_deletion::refuse_deleted_account;
use super::authorization::CLI_CLIENT_ID;
use super::caller::{PersonCallerError, VerifiedCaller};
use super::mcp_resource;
use super::session::{self, retry_at};
use super::stored::{
    DAY_MILLIS, require_stored_id, stored_id, stored_time, truncate_hour, wire_time,
};
use super::token::{Claims, LocalTokens, TokenKind, TokenSubject};
use super::{primary_key, random_id};
use crate::entity::person_sign_in::{ActiveModel, Model};
use crate::entity::{refresh_token_history, session as session_entity};
use crate::rate_limit::{
    FixedRateLimit, HashKey, LimiterKey, RateLimitError, SIGN_IN_PREFIX, SIGN_IN_USERNAME_PREFIX,
    check_two_rate_limits, hit_two_rate_limits, reset_rate_limit,
};
use crate::repository::OAuthClientRepository;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::SessionRepository;
use crate::state::rate_window;
use crate::{AccountStore, AuthState, Config, OrgTenant, OutsideTokens};

pub(super) const CLI_INACTIVITY_MILLIS: i64 = 90 * DAY_MILLIS;
const REFRESH_REUSED_REASON: &str = "refresh_reused";
const SIGNED_OUT_REASON: &str = "signed_out";

#[derive(Debug, Error)]
pub(crate) enum LoginError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(
        "This CLI's sign-in ended: {device} ended after 90 days unused. Run lorebay login {host} (add --device for a device code)."
    )]
    CliSignInEnded { device: String, host: String },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error("Too Many Requests")]
    RateLimited {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("This browser's sign-in ended. Sign in again.")]
    SessionEnded,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

impl From<AccessError> for LoginError {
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

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Identity {
    pub(crate) org_tenant: OrgTenant,
    pub(crate) account_store: Arc<dyn AccountStore>,
    pub(crate) tokens: LocalTokens,
    pub(crate) outside_tokens: Arc<OutsideTokens>,
    pub(crate) rate_limits: Arc<dyn RateLimitStore>,
    pub(crate) hash_key: HashKey,
    pub(crate) registration_window: FixedRateLimit,
    pub(crate) device_window: FixedRateLimit,
    pub(crate) device_verification_window: FixedRateLimit,
    #[builder(default = Arc::new(Notify::new()))]
    pub(crate) account_changes: Arc<Notify>,
    #[builder(default = password_check_slots())]
    pub(crate) password_checks: Arc<Semaphore>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tokens {
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_in: u64,
}

impl Identity {
    /// Opens or creates the wrapped token-signing key and validates the sign-in rate limits.
    pub async fn new(
        config: &Config,
        issuer: &str,
        parts: &Parts,
        org_tenant: OrgTenant,
    ) -> anyhow::Result<Self> {
        let hash_key = HashKey::new(config)?;
        let database = parts.get::<Database>().context("missing Database")?;
        let keys = parts
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")?;
        let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
        let tokens = LocalTokens::open(&database, keys.as_ref(), issuer, clock.as_ref()).await?;
        if let Some(index) = config
            .issuers
            .iter()
            .position(|outside| outside.issuer == tokens.issuer())
        {
            return Err(SectionsError::Invalid {
                key: format!("identity.issuers[{index}].issuer"),
                reason: "must differ from the local token issuer".into(),
            }
            .into());
        }
        Ok(Self::builder()
            .hash_key(hash_key)
            .org_tenant(org_tenant)
            .account_store(
                parts
                    .get::<Arc<dyn AccountStore>>()
                    .context("missing AccountStore")?,
            )
            .tokens(tokens)
            .outside_tokens(Arc::new(OutsideTokens::new(config)?))
            .rate_limits(
                parts
                    .get::<Arc<dyn RateLimitStore>>()
                    .context("missing RateLimitStore")?,
            )
            .registration_window(rate_window(
                config.registration_rate_limit,
                config.registration_rate_window_seconds,
                "registration_rate_limit",
            )?)
            .device_window(rate_window(
                config.device_rate_limit,
                config.device_rate_window_seconds,
                "device_rate_limit",
            )?)
            .device_verification_window(rate_window(
                config.device_verification_rate_limit,
                config.device_verification_rate_window_seconds,
                "device_verification_rate_limit",
            )?)
            .account_changes(Arc::new(Notify::new()))
            .build())
    }

    pub(crate) fn address_limit_key(&self, prefix: &str, address: IpAddr) -> LimiterKey {
        self.hash_key.limiter_key(prefix, &address_key(address))
    }

    pub(crate) fn username_limit_key(&self, prefix: &str, username: &str) -> LimiterKey {
        self.hash_key.limiter_key(prefix, username)
    }
}

impl Debug for Identity {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("Identity")
    }
}

pub(super) enum PasswordAttemptError {
    CheckedRateLimit(RateLimitError),
    HitRateLimit(RateLimitError),
    Internal(anyhow::Error),
    WrongCredentials,
}

fn map_attempt_error(clock: &dyn Clock, error: PasswordAttemptError) -> LoginError {
    match error {
        PasswordAttemptError::CheckedRateLimit(RateLimitError::Exceeded { retry_after })
        | PasswordAttemptError::HitRateLimit(RateLimitError::Exceeded { retry_after }) => {
            match retry_at(clock, retry_after) {
                Ok(retry_at) => LoginError::RateLimited {
                    retry_after,
                    retry_at,
                },
                Err(error) => LoginError::Internal(error),
            }
        }
        PasswordAttemptError::CheckedRateLimit(RateLimitError::Unavailable(error))
        | PasswordAttemptError::HitRateLimit(RateLimitError::Unavailable(error)) => {
            LoginError::Internal(error.context("sign-in rate limiter is unavailable"))
        }
        PasswordAttemptError::Internal(error) => LoginError::Internal(error),
        PasswordAttemptError::WrongCredentials => LoginError::Unauthorized,
    }
}

pub(super) async fn check_password_attempt(
    state: &AuthState,
    address: IpAddr,
    username: &str,
    password: &Secret<String>,
) -> Result<(LimiterKey, Uuid), PasswordAttemptError> {
    let address_key = state.identity.address_limit_key(SIGN_IN_PREFIX, address);
    let username_key = state
        .identity
        .username_limit_key(SIGN_IN_USERNAME_PREFIX, username);
    check_two_rate_limits(
        state.identity.rate_limits.as_ref(),
        &address_key,
        &username_key,
    )
    .await
    .map_err(PasswordAttemptError::CheckedRateLimit)?;
    let slot = Arc::clone(&state.identity.password_checks)
        .acquire_owned()
        .await
        .map_err(|error| PasswordAttemptError::Internal(error.into()))?;
    // The check runs on its own task so a dropped request keeps its slot until the check ends.
    let account_id = spawn(check_in_slot(
        Arc::clone(&state.identity),
        (address_key.clone(), username_key),
        username.to_owned(),
        password.clone(),
        slot,
    ))
    .await
    .map_err(|error| PasswordAttemptError::Internal(error.into()))??;
    let account_id = require_stored_id(&account_id)
        .map_err(|error| PasswordAttemptError::Internal(error.into()))?;
    Ok((address_key, account_id))
}

pub(crate) async fn log_in(
    state: &AuthState,
    database: &Database,
    address: IpAddr,
    username: String,
    password: Secret<String>,
) -> Result<Tokens, LoginError> {
    let (address_key, account_id) = check_password_attempt(state, address, &username, &password)
        .await
        .map_err(|error| map_attempt_error(state.clock.as_ref(), error))?;
    let transaction = database.begin_write().await?;
    let tenant = state.org_tenant.get().ok_or(LoginError::Unauthorized)?;
    let link = lock_account_link(&transaction, account_id, tenant).await?;
    let person = active_linked_person(&transaction, tenant, link)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    let (_, tokens) = create_sign_in(state, &transaction, account_id, &person).await?;
    database.commit_write(transaction).await?;
    reset_rate_limit(state.identity.rate_limits.as_ref(), &address_key)
        .await
        .map_err(|error| {
            map_attempt_error(
                state.clock.as_ref(),
                PasswordAttemptError::HitRateLimit(error),
            )
        })?;
    Ok(tokens)
}

const PASSWORD_LIMIT_WINDOW: Duration = Duration::from_secs(900);
const PASSWORD_ADDRESS_ATTEMPTS: NonZeroU32 = non_zero(5);
const PASSWORD_ADDRESS_FIRST_WAIT: Duration = Duration::from_secs(1);
const PASSWORD_ADDRESS_MAX_WAIT: Duration = Duration::from_secs(900);
const PASSWORD_USERNAME_ATTEMPTS: NonZeroU32 = non_zero(10);
const PASSWORD_USERNAME_FIRST_WAIT: Duration = Duration::from_secs(1);
const PASSWORD_USERNAME_MAX_WAIT: Duration = Duration::from_secs(60);

const fn non_zero(value: u32) -> NonZeroU32 {
    match NonZeroU32::new(value) {
        Some(value) => value,
        None => NonZeroU32::MIN,
    }
}

fn password_address_limit() -> FixedRateLimit {
    FixedRateLimit::doubling(
        PASSWORD_LIMIT_WINDOW,
        PASSWORD_ADDRESS_ATTEMPTS,
        PASSWORD_ADDRESS_FIRST_WAIT,
        PASSWORD_ADDRESS_MAX_WAIT,
    )
}

fn password_username_limit() -> FixedRateLimit {
    FixedRateLimit::doubling(
        PASSWORD_LIMIT_WINDOW,
        PASSWORD_USERNAME_ATTEMPTS,
        PASSWORD_USERNAME_FIRST_WAIT,
        PASSWORD_USERNAME_MAX_WAIT,
    )
}

fn password_check_slots() -> Arc<Semaphore> {
    // Each check holds a core for its whole run, so more at once only queue on the blocking pool.
    Arc::new(Semaphore::new(
        available_parallelism().map_or(1, NonZeroUsize::get),
    ))
}

async fn check_in_slot(
    identity: Arc<Identity>,
    (address_key, username_key): (LimiterKey, LimiterKey),
    username: String,
    password: Secret<String>,
    // Holding the slot until a failure is counted bounds the failures counted past a limit.
    _slot: OwnedSemaphorePermit,
) -> Result<String, PasswordAttemptError> {
    // A key's wait can start while this sign-in waits for its slot.
    check_two_rate_limits(identity.rate_limits.as_ref(), &address_key, &username_key)
        .await
        .map_err(PasswordAttemptError::CheckedRateLimit)?;
    let account_id = identity
        .account_store
        .check_password(None, &username, &password)
        .await
        .map_err(PasswordAttemptError::Internal)?;
    let Some(account_id) = account_id else {
        hit_two_rate_limits(
            identity.rate_limits.as_ref(),
            (&address_key, &password_address_limit()),
            (&username_key, &password_username_limit()),
        )
        .await
        .map_err(PasswordAttemptError::HitRateLimit)?;
        return Err(PasswordAttemptError::WrongCredentials);
    };
    Ok(account_id)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RefreshListener {
    External,
    Internal,
}

pub(crate) enum RefreshTarget {
    Session(Uuid),
    SignIn(Uuid),
}

pub(crate) async fn refresh(
    state: &AuthState,
    database: &Database,
    token: &str,
    listener: RefreshListener,
) -> Result<Tokens, LoginError> {
    let transaction = database.begin_write().await?;
    let hash = Secret::from(sha256_hex(token));
    let target = prepare_refresh(state, &transaction, &hash, CLI_CLIENT_ID)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    if matches!(target, RefreshTarget::Session(_)) && listener != RefreshListener::Internal {
        return Err(LoginError::Unauthorized);
    }
    lock_discovered_refresh(&transaction, &hash, &target).await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if revoke_replayed_refresh(&transaction, &hash, now).await? {
        database.commit_write(transaction).await?;
        return Err(LoginError::Unauthorized);
    }
    let tokens = match target {
        RefreshTarget::Session(account_id) => {
            session::rotate_refresh(state, &transaction, &hash, account_id, now).await?
        }
        RefreshTarget::SignIn(account) => {
            rotate_refresh(state, &transaction, &hash, account, None).await?
        }
    };
    database.commit_write(transaction).await?;
    Ok(tokens)
}

pub(crate) async fn lock_discovered_refresh(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    target: &RefreshTarget,
) -> Result<(), DbErr> {
    match target {
        RefreshTarget::Session(_) => {
            SessionRepository::builder()
                .connection(transaction)
                .build()
                .by_refresh_hash(hash.expose())
                .await?;
        }
        RefreshTarget::SignIn(_) => lock_refresh(transaction, hash).await?,
    }
    Ok(())
}

pub(crate) async fn revoke_replayed_refresh(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    now: i64,
) -> Result<bool, LoginError> {
    let history_repo = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build();
    let Some(history) = history_repo.by_hash(hash.expose(), now).await? else {
        return Ok(false);
    };
    if let Some(id) = history.agent_sign_in_id {
        AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .delete_by_id(id)
            .await?;
    }
    if let Some(id) = history.person_sign_in_id {
        PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .delete_by_id(id)
            .await?;
    }
    if let Some(id) = history.session_id {
        SessionRepository::builder()
            .connection(transaction)
            .build()
            .end(id, stored_time(now)?, REFRESH_REUSED_REASON)
            .await?;
        history_repo.delete_by_sessions(from_ref(&id)).await?;
    }
    Ok(true)
}

pub(crate) async fn lock_refresh(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
) -> Result<(), DbErr> {
    // Concurrent rotations must finish before their replay history is read.
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_refresh_hash(hash.expose())
        .await?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_refresh_hash(hash.expose())
        .await?;
    Ok(())
}

pub(crate) async fn rotate_refresh(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    account: Uuid,
    target_tenant: Option<&str>,
) -> Result<Tokens, LoginError> {
    let repository = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let sign_in = repository
        .by_refresh_hash(hash.expose())
        .await?
        .filter(|row| row.account_id == account)
        .ok_or(LoginError::Unauthorized)?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let tenant_id = sign_in.tenant_id.to_string();
    if let Some(target) = target_tenant
        && tenant_id != target
    {
        return Err(LoginError::InvalidTarget);
    }
    require_active_sign_in(
        transaction,
        &tenant_id,
        state.identity.tokens.issuer(),
        &sign_in,
        now,
    )
    .await?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(sign_in.account_id)
            .sign_in(sign_in.id)
            .kind(TokenKind::PersonSignIn)
            .tenant(Some(sign_in.tenant_id))
            .audiences(token_audiences(state, TokenKind::PersonSignIn))
            .build(),
        refresh_token.clone(),
        now,
    )?;
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .insert(refresh_token_history::ActiveModel {
            id: Set(primary_key()),
            token_hash: Set(hash.expose().clone()),
            agent_sign_in_id: Set(None),
            person_sign_in_id: Set(Some(sign_in.id)),
            session_id: Set(None),
            expires_at: Set(sign_in.expires_at),
        })
        .await?;
    let current_hour = truncate_hour(now);
    let stored_hour = truncate_hour(wire_time(sign_in.last_used_at));
    let mut model: ActiveModel = sign_in.into();
    model.refresh_token_hash = Set(sha256_hex(refresh_token.expose()));
    if current_hour > stored_hour {
        model.last_used_at = Set(stored_time(current_hour)?);
    }
    model.expires_at = Set(stored_time(sign_in_expiry(state, now))?);
    repository.update(model).await?;
    Ok(tokens)
}

pub(crate) async fn log_out(
    state: &AuthState,
    database: &Database,
    caller: VerifiedCaller,
) -> Result<(), LoginError> {
    let caller = caller.person()?;
    match &caller.sign_in {
        PersonSignIn::Cli(sign_in_id) => log_out_cli(database, caller, sign_in_id).await,
        PersonSignIn::Session(session_id) => {
            log_out_session(state, database, &caller.account_id, session_id).await
        }
    }
}

async fn log_out_cli(
    database: &Database,
    caller: &PersonCaller,
    sign_in_id: &str,
) -> Result<(), LoginError> {
    let account_id = require_stored_id(&caller.account_id)?;
    let sign_in_id = require_stored_id(sign_in_id)?;
    let transaction = database.begin_write().await?;
    lock_account_link(&transaction, account_id, &caller.tenant_id).await?;
    let repository = PersonSignInRepository::builder()
        .connection(&transaction)
        .build();
    if repository.delete(sign_in_id, account_id).await? == 0 {
        return Err(LoginError::Unauthorized);
    }
    database.commit_write(transaction).await?;
    Ok(())
}

async fn log_out_session(
    state: &AuthState,
    database: &Database,
    account_id: &str,
    session_id: &str,
) -> Result<(), LoginError> {
    let account_id = require_stored_id(account_id)?;
    let session_id = require_stored_id(session_id)?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let transaction = database.begin_write().await?;
    if AccountRepository::builder()
        .connection(&transaction)
        .build()
        .lock_for_no_key_update(account_id)
        .await?
        .is_none()
    {
        return Err(LoginError::Unauthorized);
    }
    refuse_deleted_account(&transaction, account_id).await?;
    if SessionRepository::builder()
        .connection(&transaction)
        .build()
        .end(session_id, stored_time(now)?, SIGNED_OUT_REASON)
        .await?
        == 0
    {
        return Err(LoginError::Unauthorized);
    }
    RefreshTokenHistoryRepository::builder()
        .connection(&transaction)
        .build()
        .delete_by_sessions(from_ref(&session_id))
        .await?;
    database.commit_write(transaction).await?;
    Ok(())
}

pub(crate) async fn verify(
    database: &Database,
    claims: Claims,
    clock: &dyn Clock,
) -> Result<PersonCaller, LoginError> {
    if claims.kind != TokenKind::PersonSignIn {
        return Err(LoginError::Unauthorized);
    }
    let account_id = stored_id(&claims.sub).ok_or(LoginError::Unauthorized)?;
    let sign_in_id = stored_id(&claims.sid).ok_or(LoginError::Unauthorized)?;
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let transaction = database.connection().begin().await?;
    let sign_in = PersonSignInRepository::builder()
        .connection(&transaction)
        .build()
        .read_by_id(sign_in_id)
        .await?
        .filter(|row| row.account_id == account_id)
        .ok_or(LoginError::Unauthorized)?;
    if wire_time(sign_in.expires_at) <= now {
        return Err(LoginError::Unauthorized);
    }
    let tenant_id = sign_in.tenant_id.to_string();
    refuse_deleted_account(&transaction, sign_in.account_id).await?;
    if wire_time(sign_in.last_used_at) <= now - CLI_INACTIVITY_MILLIS {
        return Err(LoginError::CliSignInEnded {
            device: sign_in.device_name,
            host: cli_host(&claims.iss),
        });
    }
    if !account_has_active_person(&transaction, sign_in.account_id, sign_in.tenant_id).await? {
        return Err(LoginError::Unauthorized);
    }
    let kind = tenant_kind(&transaction, &tenant_id).await?;
    let (person, org_role) =
        linked_caller_person(&transaction, sign_in.account_id, &tenant_id, kind)
            .await?
            .ok_or(LoginError::Unauthorized)?;
    transaction.commit().await?;
    let current_hour = truncate_hour(now);
    if truncate_hour(wire_time(sign_in.last_used_at)) != current_hour {
        let write = database.begin_write().await?;
        PersonSignInRepository::builder()
            .connection(&write)
            .build()
            .touch_last_used(sign_in.id, stored_time(current_hour)?)
            .await?;
        database.commit_write(write).await?;
    }
    Ok(PersonCaller::builder()
        .tenant_id(tenant_id)
        .account_id(sign_in.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .org_role(org_role)
        .sign_in(PersonSignIn::Cli(sign_in.id.to_string()))
        .build())
}

pub(crate) const CLI_DEVICE_NAME: &str = "Lorebay CLI";

pub(crate) async fn create_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Uuid,
    person: &Person,
) -> Result<(Uuid, Tokens), LoginError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let id = primary_key();
    let tenant_id = require_stored_id(&person.tenant_id)?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(account)
            .sign_in(id)
            .kind(TokenKind::PersonSignIn)
            .tenant(Some(tenant_id))
            .audiences(token_audiences(state, TokenKind::PersonSignIn))
            .build(),
        refresh_token.clone(),
        now,
    )?;
    let created_at = stored_time(now)?;
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(account),
        tenant_id: Set(tenant_id),
        person_id: Set(require_stored_id(&person.id)?),
        device_name: Set(CLI_DEVICE_NAME.to_owned()),
        refresh_token_hash: Set(sha256_hex(refresh_token.expose())),
        created_at: Set(created_at),
        last_used_at: Set(created_at),
        expires_at: Set(stored_time(sign_in_expiry(state, now))?),
    };
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    Ok((id, tokens))
}

pub(crate) fn token_audiences(state: &AuthState, kind: TokenKind) -> Vec<String> {
    let api = state.identity.tokens.issuer().to_owned();
    match kind {
        TokenKind::AgentSignIn => vec![mcp_resource(&state.bases), api],
        TokenKind::BrowserSession | TokenKind::PersonSignIn => vec![api],
    }
}

pub(crate) fn issue_tokens(
    state: &AuthState,
    subject: TokenSubject,
    refresh_token: Secret<String>,
    now: i64,
) -> Result<Tokens, LoginError> {
    let now = (now / 1000) as u64;
    let expires_in = state.config.access_token_lifetime_seconds;
    Ok(Tokens::builder()
        .access_token(state.identity.tokens.sign(subject, now + expires_in, now)?)
        .refresh_token(refresh_token)
        .expires_in(expires_in)
        .build())
}

pub(crate) fn new_refresh_token() -> anyhow::Result<Secret<String>> {
    Ok(Secret::from(format!("{}{}", random_id()?, random_id()?)))
}

pub(crate) fn sign_in_expiry(state: &AuthState, now: i64) -> i64 {
    now + Duration::from_secs(state.config.refresh_token_lifetime_seconds).as_millis() as i64
}

async fn require_active_sign_in(
    connection: &DatabaseTransaction,
    tenant_id: &str,
    issuer: &str,
    sign_in: &Model,
    now: i64,
) -> Result<(), LoginError> {
    if wire_time(sign_in.expires_at) <= now {
        return Err(LoginError::Unauthorized);
    }
    if wire_time(sign_in.last_used_at) <= now - CLI_INACTIVITY_MILLIS {
        return Err(LoginError::CliSignInEnded {
            device: sign_in.device_name.clone(),
            host: cli_host(issuer),
        });
    }
    linked_person(connection, sign_in.account_id, tenant_id)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    Ok(())
}

pub(crate) fn cli_host(issuer: &str) -> String {
    let Ok(url) = Url::parse(issuer) else {
        return issuer.to_owned();
    };
    if url.scheme() == "http" {
        return url.origin().ascii_serialization();
    }
    let Some(host) = url.host_str() else {
        return issuer.to_owned();
    };
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

pub(crate) async fn prepare_refresh(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    client_id: &str,
) -> Result<Option<RefreshTarget>, LoginError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if let Some(session_target) = prepare_session_refresh(transaction, hash, now).await? {
        return Ok(Some(session_target));
    }
    let Some((account, tenant)) = discover_refresh_account(transaction, hash, now).await? else {
        return Ok(None);
    };
    match lock_account_link(transaction, account, &tenant.to_string()).await {
        Ok(_) => Ok(Some(RefreshTarget::SignIn(account))),
        Err(AccessError::Tenant(TenantError::NotFound)) => {
            let (found_account, found_tenant) =
                missing_tenant_sign_in_account(transaction, hash, client_id, now).await?;
            if !account_has_active_person(transaction, found_account, found_tenant).await? {
                return Err(LoginError::Unauthorized);
            }
            Err(TenantError::NotFound.into())
        }
        Err(error) => Err(error.into()),
    }
}

async fn prepare_session_refresh(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    now: i64,
) -> Result<Option<RefreshTarget>, LoginError> {
    let Some(account_id) =
        discover_session_account_by_refresh_hash(transaction, hash.expose(), now).await?
    else {
        return Ok(None);
    };
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    refuse_deleted_account(transaction, account.id).await?;
    Ok(Some(RefreshTarget::Session(account.id)))
}

/// Reads the owning account across live hashes and unexpired history in one snapshot.
async fn discover_session_account_by_refresh_hash(
    transaction: &DatabaseTransaction,
    hash: &str,
    now: i64,
) -> Result<Option<Uuid>, DbErr> {
    use sea_orm::sea_query::ExprTrait as _;
    let mut current = Query::select()
        .column(session_entity::Column::AccountId)
        .from(session_entity::Entity)
        .and_where(session_entity::Column::RefreshTokenHash.eq(hash))
        .take();
    let replaced = Query::select()
        .column((session_entity::Entity, session_entity::Column::AccountId))
        .from(refresh_token_history::Entity)
        .inner_join(
            session_entity::Entity,
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::SessionId,
            ))
            .equals((session_entity::Entity, session_entity::Column::Id)),
        )
        .and_where(
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::TokenHash,
            ))
            .eq(hash),
        )
        .and_where(
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::ExpiresAt,
            ))
            .gt(stored_time(now)?),
        )
        .take();
    let query = current.union(UnionType::Distinct, replaced).limit(1).take();
    transaction
        .query_one(&query)
        .await?
        .map(|row| row.try_get_by_index(0))
        .transpose()
}

async fn missing_tenant_sign_in_account(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    client_id: &str,
    now: i64,
) -> Result<(Uuid, Uuid), LoginError> {
    if client_id == CLI_CLIENT_ID {
        PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_refresh_hash(hash.expose())
            .await?
            .filter(|row| {
                wire_time(row.expires_at) > now
                    && wire_time(row.last_used_at) > now - CLI_INACTIVITY_MILLIS
            })
            .map(|row| (row.account_id, row.tenant_id))
    } else {
        let client = OAuthClientRepository::new(transaction)
            .by_client_id(client_id)
            .await?
            .ok_or(LoginError::Unauthorized)?;
        AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_refresh_hash(hash.expose())
            .await?
            .filter(|row| {
                row.oauth_client_id == client.id && wire_time(row.refresh_expires_at) > now
            })
            .map(|row| (row.account_id, row.tenant_id))
    }
    .ok_or(LoginError::Unauthorized)
}

async fn discover_refresh_account(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    now: i64,
) -> Result<Option<(Uuid, Uuid)>, LoginError> {
    let people = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let agents = AgentSignInRepository::builder()
        .connection(transaction)
        .build();
    // Current rows precede history so a concurrent rotation cannot hide its account.
    if let Some(row) = people.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some((row.account_id, row.tenant_id)));
    }
    if let Some(row) = agents.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some((row.account_id, row.tenant_id)));
    }
    let history = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .by_hash(hash.expose(), now)
        .await?;
    if let Some(history) = history {
        if let Some(id) = history.person_sign_in_id {
            return Ok(people
                .read_by_id(id)
                .await?
                .map(|row| (row.account_id, row.tenant_id)));
        }
        if let Some(id) = history.agent_sign_in_id {
            return Ok(agents
                .read_by_id(id)
                .await?
                .map(|row| (row.account_id, row.tenant_id)));
        }
    }
    Ok(None)
}

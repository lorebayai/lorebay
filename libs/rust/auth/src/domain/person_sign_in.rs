use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use anyhow::{Context, anyhow};
use lorebay_core::{Person, TenantError, lock_tenant_for_write};
use lorebay_database::Database;
use lorebay_http::{RateLimitStore, address_key};
use lorebay_types::{Parts, Secret, now_millis, sha256_hex};
use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr, Set, TransactionTrait};
use thiserror::Error;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;

use super::access::{
    PersonCaller, account_matches_identity, active_linked_person, linked_person, lock_account_link,
    tenant_kind,
};
use super::account::find_account;
use super::authorization::CLI_CLIENT_ID;
use super::caller::{PersonCallerError, VerifiedCaller};
use super::token::{Claims, TokenKind, TokenSigner, TokenSubject};
use super::user_store::UserStore;
use super::{encode_random_id, primary_key, random_id, random_uuid};
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::person_sign_in::{ActiveModel, Model};
use crate::entity::refresh_token_history;
use crate::rate_limit::{
    FixedRateLimit, HashKey, LimiterKey, RateLimitError, SIGN_IN_PREFIX, SIGN_IN_USERNAME_PREFIX,
    check_two_rate_limits, hit_two_rate_limits, reset_rate_limit,
};
use crate::repository::OAuthClientRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::state::rate_window;
use crate::{AuthState, Config, OrgTenant};

#[derive(Debug, Error)]
pub(crate) enum LoginError {
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Too Many Requests")]
    RateLimited(u64),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Identity {
    pub(crate) org_tenant: OrgTenant,
    pub(crate) user_store: Arc<dyn UserStore>,
    pub(crate) signer: TokenSigner,
    pub(crate) rate_limits: Arc<dyn RateLimitStore>,
    pub(crate) hash_key: HashKey,
    pub(crate) registration_window: FixedRateLimit,
    pub(crate) device_window: FixedRateLimit,
    pub(crate) device_verification_window: FixedRateLimit,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tokens {
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_in: u64,
}

impl Identity {
    /// Loads or creates the signing key in directory and validates the sign-in rate limits.
    pub fn new(
        config: &Config,
        issuer: &str,
        directory: &Path,
        parts: &Parts,
        org_tenant: OrgTenant,
    ) -> anyhow::Result<Self> {
        let hash_key = HashKey::new(config)?;
        Ok(Self::builder()
            .hash_key(hash_key)
            .org_tenant(org_tenant)
            .user_store(
                parts
                    .get::<Arc<dyn UserStore>>()
                    .context("missing UserStore")?,
            )
            .signer(TokenSigner::load(directory, issuer)?)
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
            .build())
    }
}

impl Debug for Identity {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("Identity")
    }
}

impl From<RateLimitError> for LoginError {
    fn from(error: RateLimitError) -> Self {
        match error {
            RateLimitError::Exceeded { retry_after } => Self::RateLimited(
                retry_after
                    .as_secs()
                    .saturating_add(u64::from(retry_after.subsec_nanos() != 0))
                    .max(1),
            ),
            RateLimitError::Unavailable(error) => {
                Self::Internal(error.context("sign-in rate limiter is unavailable"))
            }
        }
    }
}

pub(super) enum PasswordAttemptError {
    CheckedRateLimit(RateLimitError),
    HitRateLimit(RateLimitError),
    Internal(anyhow::Error),
    WrongCredentials,
}

impl From<PasswordAttemptError> for LoginError {
    fn from(error: PasswordAttemptError) -> Self {
        match error {
            PasswordAttemptError::CheckedRateLimit(error)
            | PasswordAttemptError::HitRateLimit(error) => error.into(),
            PasswordAttemptError::Internal(error) => Self::Internal(error),
            PasswordAttemptError::WrongCredentials => Self::Unauthorized,
        }
    }
}

pub(super) async fn check_password_attempt(
    state: &AuthState,
    address: IpAddr,
    username: &str,
    password: &Secret<String>,
) -> Result<LimiterKey, PasswordAttemptError> {
    let address_key = state
        .identity
        .hash_key
        .limiter_key(SIGN_IN_PREFIX, &address_key(address));
    let username_key = state
        .identity
        .hash_key
        .limiter_key(SIGN_IN_USERNAME_PREFIX, username);
    check_two_rate_limits(
        state.identity.rate_limits.as_ref(),
        &address_key,
        &username_key,
    )
    .await
    .map_err(PasswordAttemptError::CheckedRateLimit)?;
    let store = Arc::clone(&state.identity.user_store);
    let supplied_username = username.to_owned();
    let password = password.clone();
    let matches = spawn_blocking(move || store.verify(&supplied_username, password.expose()))
        .await
        .map_err(|error| PasswordAttemptError::Internal(anyhow!(error)))?
        .map_err(PasswordAttemptError::Internal)?;
    if !matches {
        hit_two_rate_limits(
            state.identity.rate_limits.as_ref(),
            (&address_key, &password_address_limit()),
            (&username_key, &password_username_limit()),
        )
        .await
        .map_err(PasswordAttemptError::HitRateLimit)?;
        return Err(PasswordAttemptError::WrongCredentials);
    }
    Ok(address_key)
}

pub(crate) async fn log_in(
    state: &AuthState,
    database: &Database,
    address: IpAddr,
    username: String,
    password: Secret<String>,
) -> Result<Tokens, LoginError> {
    let address_key = check_password_attempt(state, address, &username, &password).await?;
    let transaction = begin_write(database).await?;
    // TODO(#349): use the namespace resolved from the sign-in address.
    let account = find_account(&transaction, &username)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    let tenant = state.org_tenant.get().ok_or(LoginError::Unauthorized)?;
    let link = lock_account_link(&transaction, account.id, tenant).await?;
    let person = active_linked_person(&transaction, tenant, link)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    let (_, tokens) = create_sign_in(state, &transaction, account.id, &person).await?;
    database.commit_write(transaction).await?;
    reset_rate_limit(state.identity.rate_limits.as_ref(), &address_key).await?;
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

pub(crate) async fn refresh(
    state: &AuthState,
    database: &Database,
    token: &str,
) -> Result<Tokens, LoginError> {
    let transaction = begin_write(database).await?;
    let hash = Secret::from(sha256_hex(token));
    let account = prepare_refresh(state, &transaction, &hash, CLI_CLIENT_ID)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    lock_refresh(&transaction, &hash).await?;
    let history = RefreshTokenHistoryRepository::builder()
        .connection(&transaction)
        .build()
        .by_hash(hash.expose(), now_millis().map_err(anyhow::Error::from)?)
        .await?;
    if let Some(history) = history {
        if let Some(id) = history.agent_sign_in_id {
            AgentSignInRepository::builder()
                .connection(&transaction)
                .build()
                .delete_by_id(id)
                .await?;
        }
        if let Some(id) = history.person_sign_in_id {
            PersonSignInRepository::builder()
                .connection(&transaction)
                .build()
                .delete_by_id(id)
                .await?;
        }
        database.commit_write(transaction).await?;
        return Err(LoginError::Unauthorized);
    }
    let tokens = rotate_refresh(state, &transaction, &hash, account).await?;
    database.commit_write(transaction).await?;
    Ok(tokens)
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
) -> Result<Tokens, LoginError> {
    let repository = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let sign_in = repository
        .by_refresh_hash(hash.expose())
        .await?
        .filter(|row| row.account_id == account)
        .ok_or(LoginError::Unauthorized)?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    let username = active_username(
        transaction,
        state.org_tenant.get().ok_or(LoginError::Unauthorized)?,
        &sign_in,
        now,
    )
    .await?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .username(username.as_str())
            .random_id(encode_random_id(sign_in.random_id).as_str())
            .kind(TokenKind::PersonSignIn)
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
            expires_at: Set(sign_in.expires_at),
        })
        .await?;
    let mut model: ActiveModel = sign_in.into();
    model.refresh_token_hash = Set(sha256_hex(refresh_token.expose()));
    model.expires_at = Set(stored_time(sign_in_expiry(state, now))?);
    repository.update(model).await?;
    Ok(tokens)
}

pub(crate) async fn log_out(database: &Database, caller: VerifiedCaller) -> Result<(), LoginError> {
    let caller = caller.person()?;
    let transaction = begin_write(database).await?;
    lock_account_link(
        &transaction,
        require_stored_id(&caller.account_id)?,
        &caller.tenant_id,
    )
    .await?;
    let repository = PersonSignInRepository::builder()
        .connection(&transaction)
        .build();
    if repository
        .delete(
            require_stored_id(&caller.person_sign_in_id)?,
            require_stored_id(&caller.account_id)?,
        )
        .await?
        == 0
    {
        return Err(LoginError::Unauthorized);
    }
    database.commit_write(transaction).await?;
    Ok(())
}

pub(crate) async fn verify(
    database: &DatabaseConnection,
    claims: Claims,
    org_tenant: &OrgTenant,
) -> Result<PersonCaller, LoginError> {
    let tenant_id = org_tenant.get().ok_or(LoginError::Unauthorized)?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    if claims.kind != TokenKind::PersonSignIn || claims.exp <= (now / 1000) as u64 {
        return Err(LoginError::Unauthorized);
    }
    let transaction = database.begin().await?;
    let sign_in = PersonSignInRepository::builder()
        .connection(&transaction)
        .build()
        .by_random_id(&claims.sid)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    if wire_time(sign_in.expires_at) <= now
        || !account_matches_identity(&transaction, sign_in.account_id, Some(&claims.sub)).await?
    {
        return Err(LoginError::Unauthorized);
    }
    let person = linked_person(&transaction, sign_in.account_id, tenant_id)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    if person.username != claims.sub {
        return Err(LoginError::Unauthorized);
    }
    let kind = tenant_kind(&transaction, tenant_id).await?;
    transaction.commit().await?;
    Ok(PersonCaller::builder()
        .tenant_id(tenant_id)
        .account_id(sign_in.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .person_sign_in_id(sign_in.id.to_string())
        .build())
}

const CLI_DEVICE_NAME: &str = "Lorebay CLI";

pub(crate) async fn create_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Uuid,
    person: &Person,
) -> Result<(Uuid, Tokens), LoginError> {
    let now = now_millis().map_err(anyhow::Error::from)?;
    let random_id = random_uuid().map_err(anyhow::Error::from)?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .username(person.username.as_str())
            .random_id(encode_random_id(random_id).as_str())
            .kind(TokenKind::PersonSignIn)
            .build(),
        refresh_token.clone(),
        now,
    )?;
    let id = primary_key();
    let created_at = stored_time(now)?;
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(account),
        tenant_id: Set(require_stored_id(&person.tenant_id)?),
        person_id: Set(require_stored_id(&person.id)?),
        device_name: Set(CLI_DEVICE_NAME.to_owned()),
        random_id: Set(random_id),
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

pub(crate) fn issue_tokens(
    state: &AuthState,
    subject: TokenSubject<'_>,
    refresh_token: Secret<String>,
    now: i64,
) -> Result<Tokens, LoginError> {
    let now = (now / 1000) as u64;
    let expires_in = state.config.access_token_lifetime_seconds;
    Ok(Tokens::builder()
        .access_token(state.identity.signer.sign(subject, now + expires_in, now)?)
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

pub(super) async fn begin_write(database: &Database) -> Result<DatabaseTransaction, LoginError> {
    Ok(database.begin_write().await?)
}

async fn active_username(
    connection: &DatabaseTransaction,
    tenant_id: &str,
    sign_in: &Model,
    now: i64,
) -> Result<String, LoginError> {
    if wire_time(sign_in.expires_at) <= now {
        return Err(LoginError::Unauthorized);
    }
    // TODO(#351): read the tenant from the CLI sign-in.
    let account = linked_person(connection, sign_in.account_id, tenant_id)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    Ok(account.username)
}

pub(crate) async fn prepare_refresh(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    client_id: &str,
) -> Result<Option<Uuid>, LoginError> {
    let tenant = state.org_tenant.get().ok_or(LoginError::Unauthorized)?;
    let discovered = discover_refresh_account(transaction, hash).await?;
    let locked = if let Some(account) = discovered {
        lock_account_link(transaction, account, tenant)
            .await
            .map(|_| ())
    } else {
        lock_tenant_for_write(transaction, tenant).await
    };
    match locked {
        Ok(()) => return Ok(discovered),
        Err(TenantError::NotFound) => {}
        Err(error) => return Err(error.into()),
    }
    let now = now_millis().map_err(anyhow::Error::from)?;
    let account = if client_id == CLI_CLIENT_ID {
        PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_refresh_hash(hash.expose())
            .await?
            .filter(|row| wire_time(row.expires_at) > now)
            .map(|row| row.account_id)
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
            .map(|row| row.account_id)
    }
    .ok_or(LoginError::Unauthorized)?;
    if !account_matches_identity(transaction, account, None).await? {
        return Err(LoginError::Unauthorized);
    }
    Err(TenantError::NotFound.into())
}

async fn discover_refresh_account(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
) -> Result<Option<Uuid>, LoginError> {
    let people = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let agents = AgentSignInRepository::builder()
        .connection(transaction)
        .build();
    // Current rows precede history so a concurrent rotation cannot hide its account.
    if let Some(row) = people.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some(row.account_id));
    }
    if let Some(row) = agents.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some(row.account_id));
    }
    let history = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .by_hash(hash.expose(), now_millis().map_err(anyhow::Error::from)?)
        .await?;
    if let Some(history) = history {
        if let Some(id) = history.person_sign_in_id {
            return Ok(people.read_by_id(id).await?.map(|row| row.account_id));
        }
        if let Some(id) = history.agent_sign_in_id {
            return Ok(agents.read_by_id(id).await?.map(|row| row.account_id));
        }
    }
    Ok(None)
}

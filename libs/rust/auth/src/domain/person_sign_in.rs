use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use anyhow::anyhow;
use lorebay_core::Person as Account;
use lorebay_core::{person_by_id, person_by_username};
use lorebay_http::RateLimitStore;
use lorebay_types::{Secret, now_millis, sha256_hex};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, Set, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;

use super::access::PersonCaller;
use super::caller::{PersonCallerError, VerifiedCaller};
use super::token::{Claims, TokenKind, TokenSigner, TokenSubject};
use super::user_store::UserStore;
use super::{TENANT_ID, encode_random_id, primary_key, random_id, random_uuid};
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::person_sign_in::{ActiveModel, Model};
use crate::entity::refresh_token_history;
use crate::rate_limit::{FixedRateLimit, RateLimitError, SIGN_IN_PREFIX, check_rate_limit};
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::state::rate_window;
use crate::{AuthState, Config};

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
    #[error("Unauthorized")]
    Unauthorized,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Identity {
    pub(crate) user_store: Arc<dyn UserStore>,
    pub(crate) signer: TokenSigner,
    pub(crate) rate_limits: Arc<dyn RateLimitStore>,
    pub(crate) login_window: FixedRateLimit,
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
        public_url: &str,
        directory: &Path,
        users: Arc<dyn UserStore>,
        rate_limits: Arc<dyn RateLimitStore>,
    ) -> anyhow::Result<Self> {
        Ok(Self::builder()
            .user_store(users)
            .signer(TokenSigner::load(directory, public_url)?)
            .rate_limits(rate_limits)
            .login_window(rate_window(
                config.login_rate_limit,
                config.login_rate_window_seconds,
                "login_rate_limit",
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
            RateLimitError::Unavailable => {
                Self::Internal(anyhow!("sign-in rate limiter is unavailable"))
            }
        }
    }
}

pub(crate) async fn log_in(
    state: &AuthState,
    database: &DatabaseConnection,
    address: IpAddr,
    username: String,
    password: Secret<String>,
) -> Result<Tokens, LoginError> {
    check_rate_limit(
        state.identity.rate_limits.as_ref(),
        SIGN_IN_PREFIX,
        address,
        &state.identity.login_window,
    )
    .await?;
    let store = Arc::clone(&state.identity.user_store);
    let supplied_username = username.clone();
    let matches = spawn_blocking(move || store.verify(&supplied_username, password.expose()))
        .await
        .map_err(|error| anyhow!(error))??;
    if !matches {
        return Err(LoginError::Unauthorized);
    }
    let transaction = begin_write(database).await?;
    let account = person_by_username(&transaction, TENANT_ID, &username)
        .await?
        .filter(|account| account.removed_at.is_none())
        .ok_or(LoginError::Unauthorized)?;
    let (_, tokens) = create_sign_in(state, &transaction, account).await?;
    transaction.commit().await?;
    Ok(tokens)
}

pub(crate) async fn refresh(
    state: &AuthState,
    database: &DatabaseConnection,
    token: &str,
) -> Result<Tokens, LoginError> {
    let transaction = begin_write(database).await?;
    let hash = Secret::from(sha256_hex(token));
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
        transaction.commit().await?;
        return Err(LoginError::Unauthorized);
    }
    let tokens = rotate_refresh(state, &transaction, &hash).await?;
    transaction.commit().await?;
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
) -> Result<Tokens, LoginError> {
    let repository = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let sign_in = repository
        .by_refresh_hash(hash.expose())
        .await?
        .ok_or(LoginError::Unauthorized)?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    let username = active_username(transaction, &sign_in, now).await?;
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

pub(crate) async fn log_out(
    database: &DatabaseConnection,
    caller: VerifiedCaller,
) -> Result<(), LoginError> {
    let caller = caller.person()?;
    let transaction = begin_write(database).await?;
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
    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn verify(
    database: &DatabaseConnection,
    claims: Claims,
) -> Result<PersonCaller, LoginError> {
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
    let username = active_username(&transaction, &sign_in, now).await?;
    if username != claims.sub {
        return Err(LoginError::Unauthorized);
    }
    transaction.commit().await?;
    Ok(PersonCaller::builder()
        .account_id(sign_in.account_id.to_string())
        .person_sign_in_id(sign_in.id.to_string())
        .build())
}

pub(crate) async fn create_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Account,
) -> Result<(Uuid, Tokens), LoginError> {
    let now = now_millis().map_err(anyhow::Error::from)?;
    let random_id = random_uuid().map_err(anyhow::Error::from)?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .username(account.username.as_str())
            .random_id(encode_random_id(random_id).as_str())
            .kind(TokenKind::PersonSignIn)
            .build(),
        refresh_token.clone(),
        now,
    )?;
    let id = primary_key();
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(require_stored_id(&account.id)?),
        random_id: Set(random_id),
        refresh_token_hash: Set(sha256_hex(refresh_token.expose())),
        created_at: Set(stored_time(now)?),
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

async fn begin_write(database: &DatabaseConnection) -> Result<DatabaseTransaction, LoginError> {
    Ok(database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?)
}

async fn active_username<C: ConnectionTrait>(
    connection: &C,
    sign_in: &Model,
    now: i64,
) -> Result<String, LoginError> {
    if wire_time(sign_in.expires_at) <= now {
        return Err(LoginError::Unauthorized);
    }
    let account = person_by_id(connection, TENANT_ID, &sign_in.account_id.to_string())
        .await?
        .filter(|account| account.removed_at.is_none())
        .ok_or(LoginError::Unauthorized)?;
    Ok(account.username)
}

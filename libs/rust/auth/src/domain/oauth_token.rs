use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::TenantError;
use lorebay_database::Database;
use lorebay_types::{Secret, now_millis, sha256_hex, unix_millis};
use sea_orm::{ActiveEnum as _, ConnectionTrait, DatabaseTransaction, DbErr, Set, SqlErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, account_has_active_person, linked_person, lock_account_link};
use super::authorization::{CLI_CLIENT_ID, validate_agent_name};
use super::device_sign_in::{DeviceError, exchange_device_code};
use super::person_sign_in::{
    self, LoginError, RefreshTarget, Tokens, issue_tokens, new_refresh_token, sign_in_expiry,
    token_audiences,
};
use super::primary_key;
use super::token::{TokenKind, TokenSubject};
use crate::AuthState;
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::agent_sign_in::ActiveModel;
use crate::entity::oauth_code::Model as Code;
use crate::entity::{oauth_code, refresh_token_history};
use crate::repository::OAuthClientRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, PostsSetBy};
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;

#[derive(Clone, Debug)]
pub(crate) enum TokenGrant {
    AuthorizationCode(CodeExchange),
    DeviceCode {
        client_id: String,
        device_code: Secret<String>,
        target_tenant: Option<String>,
    },
    RefreshToken(TokenRefresh),
}

impl TokenGrant {
    pub(crate) fn set_target_tenant(&mut self, tenant: String) {
        match self {
            Self::AuthorizationCode(exchange) => exchange.target_tenant = Some(tenant),
            Self::DeviceCode { target_tenant, .. } => *target_tenant = Some(tenant),
            Self::RefreshToken(refresh) => refresh.target_tenant = Some(tenant),
        }
    }
}

#[derive(Debug, Error)]
pub(crate) enum TokenError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("Agent name is already taken")]
    AgentNameTaken,
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid grant")]
    InvalidGrant,
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CodeExchange {
    pub client_id: String,
    pub code: Secret<String>,
    pub redirect_uri: String,
    pub code_verifier: Secret<String>,
    pub target_tenant: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenRefresh {
    pub client_id: String,
    pub refresh_token: Secret<String>,
    pub target_tenant: Option<String>,
}

impl From<AccessError> for TokenError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Internal(error) => Self::Internal(error),
            AccessError::Tenant(error) => Self::Tenant(error),
            AccessError::Unauthorized => Self::InvalidGrant,
        }
    }
}

impl From<LoginError> for TokenError {
    fn from(error: LoginError) -> Self {
        match error {
            LoginError::AccountDeleted => Self::AccountDeleted,
            LoginError::Caller(error) => Self::Internal(error.into()),
            LoginError::CliSignInEnded { .. }
            | LoginError::SessionEnded
            | LoginError::Unauthorized => Self::InvalidGrant,
            LoginError::Database(error) => Self::Database(error),
            LoginError::Internal(error) => Self::Internal(error),
            LoginError::Tenant(error) => Self::Tenant(error),
            LoginError::InvalidTarget => Self::InvalidTarget,
            LoginError::RateLimited { .. } => Self::Internal(anyhow::anyhow!(
                "unexpected rate limit during token issuance"
            )),
        }
    }
}

pub(crate) async fn grant_tokens(
    state: &AuthState,
    database: &Database,
    grant: TokenGrant,
) -> Result<(Tokens, Option<String>), TokenError> {
    match grant {
        TokenGrant::AuthorizationCode(input) => exchange_code(state, database, input)
            .await
            .map(|tokens| (tokens, None)),
        TokenGrant::DeviceCode {
            client_id,
            device_code,
            target_tenant,
        } => Ok(exchange_device_code(
            state,
            database,
            &client_id,
            &device_code,
            target_tenant.as_deref(),
        )
        .await
        .map(|(tokens, namespace)| (tokens, Some(namespace)))?),
        TokenGrant::RefreshToken(input) => refresh_tokens(state, database, input)
            .await
            .map(|tokens| (tokens, None)),
    }
}

async fn exchange_code(
    state: &AuthState,
    database: &Database,
    input: CodeExchange,
) -> Result<Tokens, TokenError> {
    let transaction = database.begin_write().await?;
    let repository = OauthCodeRepository::builder()
        .connection(&transaction)
        .build();
    let code = lock_code(&transaction, &input).await?;
    check_target_tenant(code.tenant_id, input.target_tenant.as_deref())?;
    let now = now_millis().map_err(anyhow::Error::from)?;
    if code.exchanged_at.is_some() {
        end_code_sign_in(&transaction, &code).await?;
        database.commit_write(transaction).await?;
        return Err(TokenError::InvalidGrant);
    }
    active_account(&transaction, code.account_id, code.tenant_id).await?;
    if let Some(id) = &code.replaces_sign_in_id {
        AgentSignInRepository::builder()
            .connection(&transaction)
            .build()
            .delete(*id, code.account_id)
            .await?;
    }
    let (id, tokens) = create_agent(state, &transaction, code.clone(), now).await?;
    let mut model: oauth_code::ActiveModel = code.into();
    model.exchanged_at = Set(Some(stored_time(now)?));
    model.replaces_sign_in_id = Set(None);
    model.agent_sign_in_id = Set(Some(id));
    repository.update(model).await?;
    database.commit_write(transaction).await?;
    Ok(tokens)
}

async fn lock_code(
    transaction: &DatabaseTransaction,
    input: &CodeExchange,
) -> Result<Code, TokenError> {
    let repository = OauthCodeRepository::builder()
        .connection(transaction)
        .build();
    let hash = sha256_hex(input.code.expose());
    let discovered = checked_code(
        transaction,
        input,
        repository.read_by_hash(&hash).await?,
        now_millis().map_err(anyhow::Error::from)?,
    )
    .await?;
    if discovered.exchanged_at.is_none()
        && !account_has_active_person(transaction, discovered.account_id, discovered.tenant_id)
            .await?
    {
        return Err(TokenError::InvalidGrant);
    }
    let tenant = discovered.tenant_id.to_string();
    if let Err(error) = lock_account_link(transaction, discovered.account_id, &tenant).await {
        return Err(match error {
            AccessError::Tenant(TenantError::NotFound) if discovered.exchanged_at.is_some() => {
                TokenError::InvalidGrant
            }
            error => error.into(),
        });
    }
    let now = now_millis().map_err(anyhow::Error::from)?;
    let code = checked_code(
        transaction,
        input,
        repository.by_hash(&hash).await?.filter(|code| {
            code.account_id == discovered.account_id && code.tenant_id == discovered.tenant_id
        }),
        now,
    )
    .await?;
    Ok(code)
}

fn validate_code_agent_name(code: &Code) -> Result<(), TokenError> {
    validate_agent_name(&code.agent_name).map_err(|_| TokenError::InvalidGrant)
}

async fn create_agent(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    code: Code,
    now: i64,
) -> Result<(Uuid, Tokens), TokenError> {
    let id = primary_key();
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(code.account_id)
            .sign_in(id)
            .kind(TokenKind::AgentSignIn)
            .tenant(Some(code.tenant_id))
            .audiences(token_audiences(state, TokenKind::AgentSignIn))
            .build(),
        refresh_token.clone(),
        now,
    )?;
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(code.account_id),
        tenant_id: Set(code.tenant_id),
        oauth_client_id: Set(code.oauth_client_id),
        name: Set(code.agent_name),
        posts: Set(code.posts.unwrap_or(false)),
        posts_source: Set(code.posts.map(|_| PostsSetBy::Person.to_value())),
        refresh_token_hash: Set(sha256_hex(refresh_token.expose())),
        refresh_expires_at: Set(stored_time(sign_in_expiry(state, now))?),
        created_at: Set(stored_time(now)?),
    };
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await
        .map_err(|error| match error.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => TokenError::AgentNameTaken,
            _ => TokenError::Database(error),
        })?;
    OAuthClientRepository::new(transaction)
        .mark_authorized(code.oauth_client_id, now)
        .await?;
    Ok((id, tokens))
}

async fn refresh_agent(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: TokenRefresh,
    hash: &Secret<String>,
    account: Uuid,
) -> Result<Tokens, TokenError> {
    let repository = AgentSignInRepository::builder()
        .connection(transaction)
        .build();
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let client = OAuthClientRepository::new(transaction)
        .by_client_id(&input.client_id)
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    let sign_in = repository
        .by_refresh_hash(hash.expose())
        .await?
        .filter(|row| {
            row.account_id == account
                && row.oauth_client_id == client.id
                && wire_time(row.refresh_expires_at) > now
        })
        .ok_or(TokenError::InvalidGrant)?;
    check_target_tenant(sign_in.tenant_id, input.target_tenant.as_deref())?;
    active_account(transaction, sign_in.account_id, sign_in.tenant_id).await?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(sign_in.account_id)
            .sign_in(sign_in.id)
            .kind(TokenKind::AgentSignIn)
            .tenant(Some(sign_in.tenant_id))
            .audiences(token_audiences(state, TokenKind::AgentSignIn))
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
            agent_sign_in_id: Set(Some(sign_in.id)),
            person_sign_in_id: Set(None),
            session_id: Set(None),
            expires_at: Set(sign_in.refresh_expires_at),
        })
        .await?;
    let mut model: ActiveModel = sign_in.into();
    model.refresh_token_hash = Set(sha256_hex(refresh_token.expose()));
    model.refresh_expires_at = Set(stored_time(sign_in_expiry(state, now))?);
    repository.update(model).await?;
    Ok(tokens)
}

async fn refresh_tokens(
    state: &AuthState,
    database: &Database,
    input: TokenRefresh,
) -> Result<Tokens, TokenError> {
    let transaction = database.begin_write().await?;
    let hash = Secret::from(sha256_hex(input.refresh_token.expose()));
    let target = person_sign_in::prepare_refresh(state, &transaction, &hash, &input.client_id)
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    person_sign_in::lock_discovered_refresh(&transaction, &hash, &target).await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if let Some(target_tenant) = input.target_tenant.as_deref() {
        check_replayed_target(&transaction, &hash, now, target_tenant).await?;
    }
    if person_sign_in::revoke_replayed_refresh(&transaction, &hash, now).await? {
        database.commit_write(transaction).await?;
        return Err(TokenError::InvalidGrant);
    }
    let RefreshTarget::SignIn(account) = target else {
        return Err(TokenError::InvalidGrant);
    };
    let tokens = if input.client_id == CLI_CLIENT_ID {
        person_sign_in::rotate_refresh(
            state,
            &transaction,
            &hash,
            account,
            input.target_tenant.as_deref(),
        )
        .await?
    } else {
        refresh_agent(state, &transaction, input, &hash, account).await?
    };
    database.commit_write(transaction).await?;
    Ok(tokens)
}

fn check_target_tenant(bound: Uuid, target: Option<&str>) -> Result<(), TokenError> {
    if let Some(target) = target
        && bound.to_string() != target
    {
        return Err(TokenError::InvalidTarget);
    }
    Ok(())
}

async fn check_replayed_target(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    now: i64,
    target_tenant: &str,
) -> Result<(), TokenError> {
    let Some(history) = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .by_hash(hash.expose(), now)
        .await?
    else {
        return Ok(());
    };
    if let Some(id) = history.agent_sign_in_id
        && let Some(sign_in) = AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(id)
            .await?
    {
        check_target_tenant(sign_in.tenant_id, Some(target_tenant))?;
    }
    if let Some(id) = history.person_sign_in_id
        && let Some(sign_in) = PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(id)
            .await?
    {
        check_target_tenant(sign_in.tenant_id, Some(target_tenant))?;
    }
    if history.session_id.is_some() {
        return Err(TokenError::InvalidTarget);
    }
    Ok(())
}

async fn active_account(
    connection: &DatabaseTransaction,
    account_id: Uuid,
    tenant_id: Uuid,
) -> Result<(), TokenError> {
    linked_person(connection, account_id, &tenant_id.to_string())
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    Ok(())
}

async fn end_code_sign_in(
    transaction: &DatabaseTransaction,
    code: &Code,
) -> Result<(), TokenError> {
    if let Some(id) = &code.agent_sign_in_id {
        AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .delete(*id, code.account_id)
            .await?;
    }
    Ok(())
}

async fn resolve_code_client<C: ConnectionTrait>(
    connection: &C,
    client_id: &str,
) -> Result<Uuid, TokenError> {
    let client = OAuthClientRepository::new(connection)
        .by_client_id(client_id)
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    Ok(client.id)
}

async fn checked_code(
    transaction: &DatabaseTransaction,
    input: &CodeExchange,
    code: Option<Code>,
    now: i64,
) -> Result<Code, TokenError> {
    let code = code.ok_or(TokenError::InvalidGrant)?;
    let challenge =
        URL_SAFE_NO_PAD.encode(digest(&SHA256, input.code_verifier.expose().as_bytes()).as_ref());
    let client = resolve_code_client(transaction, &input.client_id).await?;
    if wire_time(code.expires_at) <= now
        || code.oauth_client_id != client
        || code.redirect_uri != input.redirect_uri
        || code.code_challenge != challenge
    {
        return Err(TokenError::InvalidGrant);
    }
    if code.exchanged_at.is_none() {
        validate_code_agent_name(&code)?;
    }
    Ok(code)
}

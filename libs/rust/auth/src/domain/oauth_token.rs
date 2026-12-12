use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::TenantError;
use lorebay_database::Database;
use lorebay_types::{Secret, now_millis, sha256_hex};
use sea_orm::{
    ActiveEnum as _, ConnectionTrait, DatabaseTransaction, DbErr, Set, SqlErr, TransactionTrait,
};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, account_has_active_person, linked_person, lock_account_link};
use super::authorization::validate_agent_name;
use super::device_sign_in::{DeviceError, exchange_device_code};
use super::oauth_client::RegisteredClientMetadata;
use super::person_sign_in::{
    LoginError, RefreshTransport, Tokens, issue_tokens, new_refresh_token, refresh_with_transport,
    sign_in_expiry, token_audiences,
};
use super::primary_key;
use super::tenant_deletion::end_agent_sign_ins;
use super::token::{TokenKind, TokenSubject};
use crate::AuthState;
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::agent_sign_in::ActiveModel;
use crate::entity::oauth_code;
use crate::entity::oauth_code::Model as Code;
use crate::repository::OAuthClientRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, PostsSetBy};
use crate::repository::oauth_code::OauthCodeRepository;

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
    let (id, tokens) = create_agent(state, &transaction, code.clone(), now).await?;
    let mut model: oauth_code::ActiveModel = code.into();
    model.exchanged_at = Set(Some(stored_time(now)?));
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
    let scope = (discovered.account_id, discovered.tenant_id);
    let expected_sign_in = match discovered.agent_sign_in_id {
        Some(sign_in_id) => Some(sign_in_id),
        None => match lock_savepoint_code(transaction, input, &hash, scope).await? {
            SavepointCode::Locked(code) => return Ok(*code),
            SavepointCode::AlreadyExchanged(sign_in_id) => sign_in_id,
        },
    };
    if let Some(sign_in_id) = expected_sign_in {
        let _ = AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .lock_for_update(sign_in_id)
            .await?;
    }
    lock_checked_code(transaction, input, &hash, scope).await
}

enum SavepointCode {
    AlreadyExchanged(Option<Uuid>),
    Locked(Box<Code>),
}

async fn lock_savepoint_code(
    transaction: &DatabaseTransaction,
    input: &CodeExchange,
    hash: &str,
    scope: (Uuid, Uuid),
) -> Result<SavepointCode, TokenError> {
    let attempt = transaction.begin().await?;
    let code = match lock_checked_code(&attempt, input, hash, scope).await {
        Ok(code) => code,
        Err(error) => {
            attempt.rollback().await?;
            return Err(error);
        }
    };
    if code.exchanged_at.is_none() {
        attempt.commit().await?;
        return Ok(SavepointCode::Locked(Box::new(code)));
    }
    let sign_in_id = code.agent_sign_in_id;
    // Release the code lock before acquiring the newly discovered parent row.
    attempt.rollback().await?;
    Ok(SavepointCode::AlreadyExchanged(sign_in_id))
}

async fn lock_checked_code<C: ConnectionTrait>(
    connection: &C,
    input: &CodeExchange,
    hash: &str,
    (account_id, tenant_id): (Uuid, Uuid),
) -> Result<Code, TokenError> {
    let repository = OauthCodeRepository::builder()
        .connection(connection)
        .build();
    let now = now_millis().map_err(anyhow::Error::from)?;
    checked_code(
        connection,
        input,
        repository
            .by_hash(hash)
            .await?
            .filter(|code| code.account_id == account_id && code.tenant_id == tenant_id),
        now,
    )
    .await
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
    let client = OAuthClientRepository::new(transaction)
        .by_id(code.oauth_client_id)
        .await?
        .ok_or(TokenError::InvalidGrant)?;
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    let vendor = metadata.vendor_mark(&client.client_name);
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(code.account_id),
        tenant_id: Set(code.tenant_id),
        oauth_client_id: Set(code.oauth_client_id),
        name: Set(code.agent_name),
        tool_name: Set(client.client_name),
        tool_code: Set(metadata.software_id),
        software_version: Set(metadata.software_version),
        vendor_code: Set(vendor.code.map(str::to_owned)),
        vendor_name: Set(vendor.name),
        vendor_strength: Set(vendor.strength.as_str().to_owned()),
        posts: Set(code.posts.unwrap_or(false)),
        posts_source: Set(code
            .posts_source
            .or_else(|| code.posts.map(|_| PostsSetBy::Person.to_value()))),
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

async fn refresh_tokens(
    state: &AuthState,
    database: &Database,
    input: TokenRefresh,
) -> Result<Tokens, TokenError> {
    refresh_with_transport(
        state,
        database,
        input.refresh_token.expose(),
        RefreshTransport::OAuthToken {
            client_id: &input.client_id,
            target_tenant: input.target_tenant.as_deref(),
        },
    )
    .await
    .map_err(TokenError::from)
}

fn check_target_tenant(bound: Uuid, target: Option<&str>) -> Result<(), TokenError> {
    if let Some(target) = target
        && bound.to_string() != target
    {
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
    if let Some(id) = code.agent_sign_in_id {
        end_agent_sign_ins(transaction, &[id]).await?;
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

async fn checked_code<C: ConnectionTrait>(
    connection: &C,
    input: &CodeExchange,
    code: Option<Code>,
    now: i64,
) -> Result<Code, TokenError> {
    let code = code.ok_or(TokenError::InvalidGrant)?;
    let challenge =
        URL_SAFE_NO_PAD.encode(digest(&SHA256, input.code_verifier.expose().as_bytes()).as_ref());
    let client = resolve_code_client(connection, &input.client_id).await?;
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

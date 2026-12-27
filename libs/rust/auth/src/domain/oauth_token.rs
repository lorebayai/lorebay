use std::slice::from_ref;

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_core::{CallerError, Tenant, TenantError, namespace_name, tenants_by_id};
use lorebay_database::Database;
use lorebay_types::{Clock, Secret, sha256_hex, unix_millis};
use sea_orm::{ActiveEnum, ConnectionTrait, DatabaseTransaction, DbErr, Set, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{
    AccessError, AgentTenantLock, account_has_active_person, linked_person, lock_account_link,
    lock_agent_graph, tenant_kind,
};
use super::agent_runs::exchange_run_code;
use super::agents::coding_tool;
use super::authorization::lists_redirect;
use super::client_document::require_current_document;
use super::device_sign_in::{DeviceError, exchange_device_code};
use super::oauth_client::RegisteredClientMetadata;
use super::person_sign_in::{
    LoginError, RefreshTransport, Tokens, issue_tokens, new_refresh_token, refresh_with_transport,
    token_audiences,
};
use super::plugin_offer::mark_codex_offer_pending;
use super::primary_key;
use super::tenant_deletion::end_agent_sign_ins;
use super::token::{TokenKind, TokenSubject};
use crate::AuthState;
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::agent_sign_in::ActiveModel;
use crate::entity::oauth_code::Model as Code;
use crate::entity::{oauth_client, oauth_code};
use crate::problem::too_many_sign_ins_sentence;
use crate::repository::OAuthClientRepository;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::{AgentSignInRepository, SignInKind};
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
    RunCode(RunCodeExchange),
}

#[derive(Debug, Error)]
pub(crate) enum TokenError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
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
    #[error("{0}")]
    TooManySignIns(String),
    #[error("{0}")]
    WrongVendor(String),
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RunCodeExchange {
    pub client_id: String,
    pub code: Secret<String>,
    pub target_tenant: Option<String>,
}

impl From<AccessError> for TokenError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentEnded { .. } | AccessError::AgentSponsorDeparted(_) => {
                Self::InvalidGrant
            }
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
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
            LoginError::AccountStopped => Self::AccountStopped,
            LoginError::AgentSponsorDeparted(_)
            | LoginError::AgentSignInEnded { .. }
            | LoginError::CliSignInEnded { .. }
            | LoginError::SessionEnded
            | LoginError::Unauthorized => Self::InvalidGrant,
            LoginError::Database(error) => Self::Database(error),
            LoginError::Internal(error) => Self::Internal(error),
            LoginError::Idempotency(error) => Self::Internal(error.into()),
            LoginError::Tenant(error) => Self::Tenant(error),
            LoginError::InvalidTarget => Self::InvalidTarget,
        }
    }
}

pub(crate) async fn grant_tokens(
    state: &AuthState,
    database: &Database,
    grant: TokenGrant,
) -> Result<(Tokens, Option<Tenant>), TokenError> {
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
        .map(|(tokens, tenant)| (tokens, Some(tenant)))?),
        TokenGrant::RefreshToken(input) => refresh_tokens(state, database, input)
            .await
            .map(|tokens| (tokens, None)),
        TokenGrant::RunCode(input) => exchange_run_code(state, database, input)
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
    let (code, client) = lock_code(&transaction, &input, state.clock.as_ref()).await?;
    check_target_tenant(code.tenant_id, input.target_tenant.as_deref())?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if code.exchanged_at.is_some() {
        end_code_sign_in(state, &transaction, &code, now).await?;
        database.commit_write(transaction).await?;
        return Err(TokenError::InvalidGrant);
    }
    active_account(&transaction, code.account_id, code.tenant_id).await?;
    require_usable_app(state, &client, &code.redirect_uri)?;
    let live_count = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .count_non_ended_for_account_tenant(code.account_id, code.tenant_id)
        .await?;
    if live_count >= u64::from(state.settings.agent_sign_in_limit) {
        let tenant_id = code.tenant_id.to_string();
        let tenant = tenants_by_id(&transaction, from_ref(&tenant_id))
            .await?
            .remove(&tenant_id)
            .ok_or(TokenError::InvalidGrant)?;
        let kind = tenant_kind(&transaction, &tenant_id).await?;
        let namespace = namespace_name(kind, tenant.name).name;
        let detail = too_many_sign_ins_sentence(state.settings.agent_sign_in_limit, &namespace);
        let mut model: oauth_code::ActiveModel = code.into();
        model.exchanged_at = Set(Some(stored_time(now)?));
        model.agent_sign_in_id = Set(None);
        repository.update(model).await?;
        database.commit_write(transaction).await?;
        return Err(TokenError::TooManySignIns(detail));
    }
    let (id, tokens) = create_agent(state, &transaction, &code, client, now).await?;
    let mut model: oauth_code::ActiveModel = code.into();
    model.exchanged_at = Set(Some(stored_time(now)?));
    model.agent_sign_in_id = Set(Some(id));
    repository.update(model).await?;
    database.commit_write(transaction).await?;
    Ok(tokens)
}

// A document can be withdrawn, or change its list, between the consent and this first exchange.
fn require_usable_app(
    state: &AuthState,
    client: &oauth_client::Model,
    redirect_uri: &str,
) -> Result<(), TokenError> {
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    require_current_document(state, client).map_err(|_| TokenError::InvalidGrant)?;
    if !lists_redirect(&metadata, redirect_uri) {
        return Err(TokenError::InvalidGrant);
    }
    Ok(())
}

async fn lock_code(
    transaction: &DatabaseTransaction,
    input: &CodeExchange,
    clock: &dyn Clock,
) -> Result<(Code, oauth_client::Model), TokenError> {
    let repository = OauthCodeRepository::builder()
        .connection(transaction)
        .build();
    let hash = sha256_hex(input.code.expose());
    let (discovered, client) = checked_code(
        transaction,
        input,
        repository.read_by_hash(&hash).await?,
        unix_millis(clock.now()).map_err(anyhow::Error::from)?,
    )
    .await?;
    if discovered.exchanged_at.is_none()
        && !account_has_active_person(transaction, discovered.account_id, discovered.tenant_id)
            .await?
    {
        return Err(TokenError::InvalidGrant);
    }
    let tenant = discovered.tenant_id.to_string();
    let lock_result = if discovered.exchanged_at.is_none() {
        lock_codex_offer_account(transaction, discovered.account_id, &client).await?;
        lock_agent_graph(
            transaction,
            discovered.account_id,
            &tenant,
            AgentTenantLock::Write,
        )
        .await
    } else {
        lock_account_link(transaction, discovered.account_id, &tenant).await
    };
    if let Err(error) = lock_result {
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
        None => match lock_savepoint_code(transaction, input, &hash, scope, clock).await? {
            SavepointCode::Locked(locked) => return Ok(*locked),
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
    lock_checked_code(transaction, input, &hash, scope, clock).await
}

async fn lock_codex_offer_account(
    transaction: &DatabaseTransaction,
    account: Uuid,
    client: &oauth_client::Model,
) -> Result<(), TokenError> {
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    if coding_tool(metadata.software_id.as_deref(), &client.client_name) == "codex" {
        // The earlier-connection check spans organizations, so serialize Codex sign-ins by account.
        AccountRepository::builder()
            .connection(transaction)
            .build()
            .lock_for_no_key_update(account)
            .await?;
    }
    Ok(())
}

enum SavepointCode {
    AlreadyExchanged(Option<Uuid>),
    Locked(Box<(Code, oauth_client::Model)>),
}

async fn lock_savepoint_code(
    transaction: &DatabaseTransaction,
    input: &CodeExchange,
    hash: &str,
    scope: (Uuid, Uuid),
    clock: &dyn Clock,
) -> Result<SavepointCode, TokenError> {
    let attempt = transaction.begin().await?;
    let (code, client) = match lock_checked_code(&attempt, input, hash, scope, clock).await {
        Ok(locked) => locked,
        Err(error) => {
            attempt.rollback().await?;
            return Err(error);
        }
    };
    if code.exchanged_at.is_none() {
        attempt.commit().await?;
        return Ok(SavepointCode::Locked(Box::new((code, client))));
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
    clock: &dyn Clock,
) -> Result<(Code, oauth_client::Model), TokenError> {
    let repository = OauthCodeRepository::builder()
        .connection(connection)
        .build();
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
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

async fn create_agent(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    code: &Code,
    client: oauth_client::Model,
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
    let sponsor_person_id = Uuid::parse_str(
        &linked_person(transaction, code.account_id, &code.tenant_id.to_string())
            .await?
            .ok_or(TokenError::InvalidGrant)?
            .id,
    )
    .map_err(anyhow::Error::from)?;
    let model = agent_sign_in_model(
        state,
        code,
        &client,
        &refresh_token,
        (id, sponsor_person_id, now),
    )?;
    let connection = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    mark_codex_offer_pending(state, transaction, connection).await?;
    OAuthClientRepository::new(transaction)
        .mark_authorized(code.oauth_client_id, now)
        .await?;
    Ok((id, tokens))
}

fn agent_sign_in_model(
    state: &AuthState,
    code: &Code,
    client: &oauth_client::Model,
    refresh_token: &Secret<String>,
    (id, sponsor_person_id, now): (Uuid, Uuid, i64),
) -> Result<ActiveModel, TokenError> {
    let mut model = ActiveModel {
        id: Set(id),
        account_id: Set(code.account_id),
        tenant_id: Set(code.tenant_id),
        redirect_uri: Set(Some(code.redirect_uri.clone())),
        sponsor_person_id: Set(sponsor_person_id),
        kind: Set(SignInKind::Tool.to_value()),
        first_used_at: Set(None),
        last_used_at: Set(None),
        unused_notified_at: Set(None),
        ended_at: Set(None),
        end_reason: Set(None),
        end_actor_id: Set(None),
        posts: Set(code.posts.ok_or(TokenError::InvalidGrant)?),
        posts_source: Set(code.posts_source.clone()),
        refresh_token_hash: Set(Some(sha256_hex(refresh_token.expose()))),
        refresh_expires_at: Set(Some(stored_time(state.agent_timers.deadline(now)?)?)),
        renewal_token_hash: Set(None),
        renewal_token_generation: Set(0),
        created_at: Set(stored_time(now)?),
        ..Default::default()
    };
    set_client(&mut model, client)?;
    Ok(model)
}

/// Sets the client, tool and vendor that a sign-in's row records.
pub(super) fn set_client(
    model: &mut ActiveModel,
    client: &oauth_client::Model,
) -> Result<(), TokenError> {
    let metadata =
        RegisteredClientMetadata::parse(&client.metadata).map_err(anyhow::Error::from)?;
    let vendor = metadata.vendor_mark(client);
    model.oauth_client_id = Set(client.id);
    model.tool_name = Set(client.client_name.clone());
    model.tool_code = Set(metadata.software_id);
    model.software_version = Set(metadata.software_version);
    model.vendor_code = Set(vendor.code.map(str::to_owned));
    model.vendor_name = Set(vendor.name);
    model.vendor_strength = Set(vendor.strength.as_str().to_owned());
    Ok(())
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

pub(super) fn check_target_tenant(bound: Uuid, target: Option<&str>) -> Result<(), TokenError> {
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
    state: &AuthState,
    transaction: &DatabaseTransaction,
    code: &Code,
    now: i64,
) -> Result<(), TokenError> {
    if let Some(id) = code.agent_sign_in_id {
        let row = AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(id)
            .await?;
        let ending = super::agent_ending::AgentEnding::new(now, "code_replayed", None);
        if end_agent_sign_ins(transaction, &[id], ending.clone()).await? > 0
            && let Some(row) = row
        {
            super::agent_notices::append_connection_notice(
                &state.library,
                transaction,
                &row,
                &ending,
            )
            .await
            .map_err(anyhow::Error::from)?;
        }
    }
    Ok(())
}

async fn resolve_code_client<C: ConnectionTrait>(
    connection: &C,
    client_id: &str,
) -> Result<oauth_client::Model, TokenError> {
    OAuthClientRepository::new(connection)
        .by_client_id(client_id)
        .await?
        .ok_or(TokenError::InvalidGrant)
}

async fn checked_code<C: ConnectionTrait>(
    connection: &C,
    input: &CodeExchange,
    code: Option<Code>,
    now: i64,
) -> Result<(Code, oauth_client::Model), TokenError> {
    let code = code.ok_or(TokenError::InvalidGrant)?;
    let challenge =
        URL_SAFE_NO_PAD.encode(digest(&SHA256, input.code_verifier.expose().as_bytes()).as_ref());
    let client = resolve_code_client(connection, &input.client_id).await?;
    if wire_time(code.expires_at) <= now
        || code.oauth_client_id != client.id
        || code.redirect_uri != input.redirect_uri
        || code.code_challenge != challenge
    {
        return Err(TokenError::InvalidGrant);
    }
    Ok((code, client))
}

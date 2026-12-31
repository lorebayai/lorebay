use std::time::Duration;

use lorebay_core::{
    ActorChannel, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerError,
    FreshAction, FreshAsk, FreshNeed, HeldJoin, LibraryState, RecordRef, Refs, SpaceAccessError,
    SpaceError, SpaceRole, TenantError, TokenGrant, TokenIdentity, TokenRequestState, Write,
    WriteOperation, check_personal_token_space, check_personal_token_space_membership,
    hold_personal_token, token_requests_in,
};
use lorebay_database::begin_read;
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RouteCall, claim_write,
};
use lorebay_types::{Clock, Secret, Surface, sha256_hex, unix_millis};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set, SqlErr};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller_resolver::{VerifierParts, map_verification_refusal};
use crate::token_verifier::{PERSONAL_TOKEN_METHOD, Verified};

use super::access::{
    AccessError, active_linked_person, linked_caller_person, lock_account_link, reads_only,
    save_use, tenant_kind,
};
use super::account_deletion::refuse_inactive_account;
use super::caller::VerifiedCaller;
use super::named_agents::build_keyed_write;
use super::person_sign_in::new_refresh_token;
use super::primary_key;
use super::stored::{DAY_MILLIS, require_stored_id, stored_time};
use super::write::{PreparedWrite, finish_write, rollback};
use crate::AuthState;
use crate::entity::personal_token::{ActiveModel, Model};
use crate::repository::personal_token::PersonalTokenRepository;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct NewToken {
    pub name: String,
    pub space: Option<String>,
    #[serde(default = "read_grant")]
    pub can: TokenGrant,
    #[serde(default = "default_expiry")]
    pub expires: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedToken {
    pub row: Model,
    pub secret: Option<Secret<String>>,
}

#[derive(Debug, Error)]
pub(crate) enum PersonalTokenError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("The requested token life exceeds the server's longest token life.")]
    ExpiryTooLong,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid token {0}")]
    Invalid(&'static str),
    #[error("That token name is already in use.")]
    NameTaken,
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("You can only read here, so your token can only read.")]
    ViewerReadOnly,
}

impl From<SpaceError> for PersonalTokenError {
    fn from(error: SpaceError) -> Self {
        match error {
            SpaceError::Access(error) => Self::Space(error),
            SpaceError::Caller(error) => Self::Caller(error),
            SpaceError::Database(error) => Self::Database(error),
            SpaceError::Tenant(error) => Self::Tenant(error),
            SpaceError::Internal(error) => Self::Internal(error),
            other => Self::Internal(other.into()),
        }
    }
}

pub(crate) async fn create(
    state: &AuthState,
    caller: &VerifiedCaller,
    input: NewToken,
    key: IdempotencyKey,
) -> Result<CreatedToken, PersonalTokenError> {
    let person = caller.person().map_err(|_| CallerError::PersonRequired)?;
    let caller = caller.library_caller();
    let owner = (
        require_stored_id(&person.account_id)?,
        require_stored_id(&person.tenant_id)?,
    );
    let keyed = build_keyed_write(
        IdempotencyCaller::Account(owner.0),
        &input,
        key,
        RouteCall::builder()
            .method("POST")
            .route("/v1/namespaces/{namespace}/tokens")
            .tenant_id(Some(owner.1))
            .build(),
        state.clock.now(),
    )?;
    let tx = state.database.begin_write().await?;
    let result = state
        .library
        .run_write_in_transaction(&tx, async |write| {
            create_in(state, write, &caller, (&input, &keyed)).await
        })
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, tx, result, "token creation").await
}

async fn create_in(
    state: &AuthState,
    write: &mut Write<'_>,
    caller: &Caller,
    (input, keyed): (&NewToken, &KeyedWrite),
) -> Result<CreatedToken, PersonalTokenError> {
    let claim = claim_write(write.transaction(), keyed).await?;
    let held = match write.begin_token_creation(caller).await? {
        Allowance::Allowed => None,
        Allowance::Hold(held) => Some(held),
        Allowance::Refused(refusal) => return Err(CallerError::Refused(refusal).into()),
        Allowance::TokenHeld(reason) => {
            return Err(CallerError::TokenHeld {
                name: Some(input.name.clone()),
                reason,
            }
            .into());
        }
    };
    let (owner, read_only) = lock_owner(write, caller).await?;
    if let Claim::Recorded(outcome) = &claim {
        let id = *outcome.result_ids.first().ok_or(TenantError::NotFound)?;
        let row = PersonalTokenRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(id)
            .await?
            .filter(|r| r.account_id == owner.0 && r.tenant_id == owner.1)
            .ok_or(TenantError::NotFound)?;
        write.finish_without_record();
        return Ok(CreatedToken { row, secret: None });
    }
    let created = create_new(
        (state.settings.token_name_length, state.clock.as_ref()),
        write,
        caller,
        (input, Some(keyed)),
        (owner, read_only, held.as_ref()),
    )
    .await?;
    let row = &created.row;
    let Claim::Fresh(claim) = claim else {
        return Err(anyhow::anyhow!("Missing token write claim").into());
    };
    claim
        .record(
            write.transaction(),
            &RecordedOutcome {
                status: if row.request_id.is_some() { 202 } else { 201 },
                result_ids: vec![row.id],
                erasure_entry_id: None,
            },
        )
        .await?;
    record(write, caller, WriteOperation::CreateToken, row);
    Ok(created)
}

pub(crate) async fn revoke(
    state: &AuthState,
    verified: &VerifiedCaller,
    target: &str,
) -> Result<Model, PersonalTokenError> {
    verified.person().map_err(|_| CallerError::PersonRequired)?;
    let caller = verified.library_caller();
    let tx = state.database.begin_write().await?;
    let result = state
        .library
        .run_write_in_transaction(&tx, async |write| {
            write
                .begin_operation(&caller, WriteOperation::RevokeToken, CallTarget::None)
                .await??;
            let owner = (
                require_stored_id(verified.account_id())?,
                require_stored_id(&caller.tenant_id)?,
            );
            let link = lock_account_link(write.transaction(), owner.0, &caller.tenant_id).await?;
            active_linked_person(write.transaction(), &caller.tenant_id, link)
                .await?
                .ok_or(TenantError::NotFound)?;
            let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
            let (row, _) = revoke_owned(write.transaction(), owner, target, now).await?;
            write.finish_without_record();
            Ok::<_, PersonalTokenError>(row)
        })
        .await;
    match result {
        Ok(outcome) => {
            state.database.commit_write(tx).await?;
            Ok(outcome.value)
        }
        Err(error) => {
            rollback(tx, "token revocation").await;
            Err(error)
        }
    }
}

pub(super) async fn revoke_owned(
    tx: &DatabaseTransaction,
    owner: (Uuid, Uuid),
    target: &str,
    now: DateTimeWithTimeZone,
) -> Result<(Model, bool), PersonalTokenError> {
    let repo = PersonalTokenRepository::builder().connection(tx).build();
    let row = repo
        .owned(owner, target)
        .await?
        .ok_or(TenantError::NotFound)?;
    if row.ended_at.is_some() {
        return Ok((row, false));
    }
    let row = repo
        .end(&[row.id], now, "revoked", None)
        .await?
        .pop()
        .ok_or(TenantError::NotFound)?;
    Ok((row, true))
}

pub(crate) fn identity(row: &Model) -> Result<TokenIdentity, DbErr> {
    Ok(TokenIdentity {
        id: row.id.to_string(),
        name: row.name.clone(),
        space: row.space_id,
        can: match row.can.as_str() {
            "read" => TokenGrant::Read,
            "read-write" => TokenGrant::ReadWrite,
            _ => return Err(DbErr::Type("Invalid token grant".into())),
        },
    })
}

pub(crate) fn require_live(row: &Model, now: i64) -> Result<(), CallerError> {
    let name = row.name.clone();
    match row.end_state.as_deref() {
        Some("revoked") => return Err(CallerError::TokenRevoked { name }),
        Some("stopped") => {
            return Err(CallerError::TokenStopped {
                name,
                reason: row.reason_name.clone().unwrap_or_default(),
            });
        }
        _ => {}
    }
    if row.expires_at.timestamp_millis() <= now {
        return Err(CallerError::TokenExpired {
            name,
            at: row.expires_at.format("%Y-%m-%d").to_string(),
        });
    }
    Ok(())
}

pub(super) fn record(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    row: &Model,
) {
    write.record(
        operation,
        &caller.tenant_id,
        vec![
            Refs::builder()
                .record(Some(RecordRef::builder().kind("token").id(row.id).build()))
                .build(),
        ],
    );
}

pub(super) fn validate(input: &NewToken, name_length: usize) -> Result<i64, PersonalTokenError> {
    if input.name.is_empty()
        || input.name.len() > name_length
        || !input
            .name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err(PersonalTokenError::Invalid("name"));
    }
    parse_expiry_days(&input.expires)
}

pub(super) fn parse_expiry_days(expires: &str) -> Result<i64, PersonalTokenError> {
    match expires {
        "7d" => Ok(7),
        "30d" => Ok(30),
        "90d" => Ok(90),
        "365d" => Ok(365),
        _ => Err(PersonalTokenError::Invalid("expires")),
    }
}

fn read_grant() -> TokenGrant {
    TokenGrant::Read
}
fn default_expiry() -> String {
    "30d".into()
}

pub(crate) fn verification_call(caller: &Caller) -> CallContext<'_> {
    CallContext::builder()
        .caller(caller)
        .operation(CallOperation::Read("verify_personal_token"))
        .target(CallTarget::None)
        .build()
}

pub(crate) async fn verify(
    parts: &VerifierParts,
    bearer: &Secret<String>,
) -> anyhow::Result<Option<Verified>> {
    if !parts.released.contains(Surface("tokens")) {
        return Err(CallerError::TokensOff.into());
    }
    let tx = begin_read(&parts.connection).await?;
    let Some(row) = PersonalTokenRepository::builder()
        .connection(&tx)
        .build()
        .by_hash(&sha256_hex(bearer.expose()))
        .await?
    else {
        return Ok(None);
    };
    if let Err(error) = refuse_inactive_account(&tx, row.account_id).await {
        return map_verification_refusal(error);
    }
    require_live(&row, unix_millis(parts.clock.now())?)?;
    require_approved(&tx, &row).await?;
    let Some(token) = checked_identity(parts, &tx, &row).await? else {
        return Ok(None);
    };
    tx.commit().await?;
    let now = unix_millis(parts.clock.now())?;
    if parts
        .identity
        .settings
        .cli_use_at(row.last_used_at.timestamp_millis())
        < parts.identity.settings.cli_use_at(now)
    {
        save_use(&parts.database, async |write| {
            Ok(PersonalTokenRepository::builder()
                .connection(write)
                .build()
                .touch(row.id, stored_time(now)?)
                .await?)
        })
        .await;
    }
    Ok(Some(
        Verified::builder()
            .token(Some(token))
            .account(row.account_id.to_string())
            .session(row.id.to_string())
            .method(PERSONAL_TOKEN_METHOD)
            .audiences(vec![parts.identity.tokens.issuer().into()])
            .tenant(Some(row.tenant_id.to_string()))
            .expires_at(Some(row.expires_at.to_utc()))
            .build(),
    ))
}

async fn checked_identity(
    parts: &VerifierParts,
    tx: &sea_orm::DatabaseTransaction,
    row: &Model,
) -> anyhow::Result<Option<TokenIdentity>> {
    let tenant = row.tenant_id.to_string();
    let kind = tenant_kind(tx, &tenant).await?;
    let person = match linked_caller_person(tx, row.account_id, &tenant, kind).await {
        Ok(person) => person,
        Err(error) => return map_verification_refusal(error),
    };
    let Some((person, role)) = person.filter(|(person, _)| person.id == row.person_id.to_string())
    else {
        return Ok(None);
    };
    let token = identity(row)?;
    let caller = Caller::builder()
        .token(Some(token.clone()))
        .account_id(Some(row.account_id.to_string()))
        .person_id(person.id)
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_id(tenant)
        .tenant_kind(kind)
        .org_role(role)
        .channel(Some(ActorChannel::WebApi))
        .build();
    let call = verification_call(&caller);
    if let Allowance::TokenHeld(reason) = parts.caller_policy.allow(tx, &call).await? {
        return Err(CallerError::TokenHeld {
            name: Some(row.name.clone()),
            reason,
        }
        .into());
    }
    Ok(Some(token))
}

async fn require_approved(tx: &sea_orm::DatabaseTransaction, row: &Model) -> anyhow::Result<()> {
    if let Some(id) = row.request_id {
        let requests = token_requests_in(tx, &row.tenant_id.to_string(), &[id]).await?;
        match requests.get(&id) {
            Some(TokenRequestState::Waiting(whom)) => {
                return Err(CallerError::TokenWaiting {
                    name: row.name.clone(),
                    whom: whom.clone(),
                }
                .into());
            }
            Some(TokenRequestState::Approved) => {}
            _ => anyhow::bail!("Token approval is missing or ended without stopping its token"),
        }
    }
    Ok(())
}

pub(super) async fn lock_owner(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<((Uuid, Uuid), bool), PersonalTokenError> {
    let owner = (
        require_stored_id(
            caller
                .account_id
                .as_deref()
                .ok_or(CallerError::PersonRequired)?,
        )?,
        require_stored_id(&caller.tenant_id)?,
    );
    let link = lock_account_link(write.transaction(), owner.0, &caller.tenant_id).await?;
    let person = active_linked_person(write.transaction(), &caller.tenant_id, link)
        .await?
        .filter(|p| p.id == caller.person_id)
        .ok_or(TenantError::NotFound)?;
    Ok((owner, reads_only(&person)))
}

pub(super) async fn check_token_life(
    library: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    days: i64,
) -> Result<(), PersonalTokenError> {
    let life =
        Duration::from_secs(u64::try_from(days * DAY_MILLIS / 1000).map_err(anyhow::Error::from)?);
    if library
        .caller_policy()
        .longest_token_life(tx, caller)
        .await?
        .is_some_and(|max| life > max)
    {
        return Err(PersonalTokenError::ExpiryTooLong);
    }
    Ok(())
}

pub(super) async fn create_new(
    (name_length, clock): (usize, &dyn Clock),
    write: &mut Write<'_>,
    caller: &Caller,
    (input, fresh): (&NewToken, Option<&KeyedWrite>),
    (owner, read_only, held): ((Uuid, Uuid), bool, Option<&HeldJoin>),
) -> Result<CreatedToken, PersonalTokenError> {
    let days = validate(input, name_length)?;
    check_token_life(write.state(), write.transaction(), caller, days).await?;
    if input.can == TokenGrant::ReadWrite && read_only {
        return Err(PersonalTokenError::ViewerReadOnly);
    }
    let precheck_space = match input.space.as_deref() {
        Some(reference) => {
            let (id, role, _) =
                check_personal_token_space_membership(write, caller, reference).await?;
            if input.can == TokenGrant::ReadWrite && role == SpaceRole::Viewer {
                return Err(PersonalTokenError::ViewerReadOnly);
            }
            Some(id)
        }
        None => None,
    };
    if let Some(keyed) = fresh {
        require_fresh_token(write.state(), write, caller, (&input.name, keyed)).await?;
    }
    let token_id = primary_key();
    let hold_request =
        open_token_hold(write, caller, (token_id, precheck_space), input, held).await?;
    let space = match input.space.as_deref() {
        Some(reference) => {
            let (id, role) = check_personal_token_space(write, caller, reference).await?;
            if input.can == TokenGrant::ReadWrite && role == SpaceRole::Viewer {
                return Err(PersonalTokenError::ViewerReadOnly);
            }
            Some(id)
        }
        None => None,
    };
    let now = stored_time(unix_millis(clock.now()).map_err(anyhow::Error::from)?)?;
    let repo = PersonalTokenRepository::builder()
        .connection(write.transaction())
        .build();
    let removed = repo.remove_expired_name(owner, &input.name, now).await?;
    if repo.by_name(owner, &input.name).await?.is_some() {
        return Err(PersonalTokenError::NameTaken);
    }
    let secret = Secret::from(format!("lbt_{}.{}", owner.1, new_refresh_token()?.expose()));
    let mut model = token_model(caller, owner, input, (now, days, space), &secret)?;
    model.id = Set(token_id);
    if let Some((request, held)) = hold_request {
        model.request_id = Set(Some(request));
        model.reason_code = Set(Some(held.code.into()));
        model.reason_name = Set(Some(held.line.english()));
    }
    let row = persist_new_token(write, caller, model, removed).await?;
    Ok(CreatedToken {
        row,
        secret: Some(secret),
    })
}

async fn open_token_hold<'a>(
    write: &mut Write<'_>,
    caller: &Caller,
    (token_id, space): (Uuid, Option<Uuid>),
    input: &NewToken,
    held: Option<&'a HeldJoin>,
) -> Result<Option<(Uuid, &'a HeldJoin)>, PersonalTokenError> {
    let Some(held) = held else {
        return Ok(None);
    };
    let token = TokenIdentity::builder()
        .id(token_id.to_string())
        .name(input.name.clone())
        .space(space)
        .can(input.can)
        .build();
    let request = hold_personal_token(write, caller, &token, held).await?;
    Ok(Some((request, held)))
}

async fn persist_new_token(
    write: &mut Write<'_>,
    caller: &Caller,
    model: ActiveModel,
    removed: Option<Model>,
) -> Result<Model, PersonalTokenError> {
    let row = PersonalTokenRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(model)
        .await
        .map_err(token_insert_error)?;
    if let Some(removed) = removed {
        record(
            write,
            caller,
            WriteOperation::DeleteExpiredSignIns,
            &removed,
        );
    }
    Ok(row)
}

pub(super) async fn require_fresh_token(
    library: &LibraryState,
    write: &Write<'_>,
    caller: &Caller,
    (target, keyed): (&str, &KeyedWrite),
) -> Result<(), PersonalTokenError> {
    library
        .require_fresh_sign_in(
            write.transaction(),
            caller,
            FreshAsk {
                need: FreshNeed::Write(keyed),
                action: FreshAction {
                    operation: "create_token",
                    step: "step.create_token",
                    target,
                },
            },
        )
        .await
        .map_err(|e| match e.downcast::<CallerError>() {
            Ok(e) => PersonalTokenError::Caller(e),
            Err(e) => e.into(),
        })?;
    Ok(())
}

fn token_insert_error(error: DbErr) -> PersonalTokenError {
    match error.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(detail))
            if detail.contains("personal_token_account_id_tenant_id_name_key")
                || detail.contains(
                    "personal_token.account_id, personal_token.tenant_id, personal_token.name",
                ) =>
        {
            PersonalTokenError::NameTaken
        }
        _ => error.into(),
    }
}

fn token_model(
    caller: &Caller,
    owner: (Uuid, Uuid),
    input: &NewToken,
    (now, days, space): (DateTimeWithTimeZone, i64, Option<Uuid>),
    secret: &Secret<String>,
) -> Result<ActiveModel, PersonalTokenError> {
    Ok(ActiveModel {
        id: Set(primary_key()),
        account_id: Set(owner.0),
        tenant_id: Set(owner.1),
        person_id: Set(require_stored_id(caller.person_id())?),
        name: Set(input.name.clone()),
        space_id: Set(space),
        can: Set(match input.can {
            TokenGrant::Read => "read",
            TokenGrant::ReadWrite => "read-write",
        }
        .into()),
        secret_hash: Set(sha256_hex(secret.expose())),
        expires_at: Set(stored_time(now.timestamp_millis() + days * DAY_MILLIS)?),
        last_used_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
        ended_at: Set(None),
        end_state: Set(None),
        reason_code: Set(None),
        reason_name: Set(None),
        request_id: Set(None),
    })
}

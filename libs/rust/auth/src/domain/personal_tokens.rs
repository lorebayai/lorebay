use lorebay_core::{
    CallTarget, Caller, CallerError, FreshAction, FreshAsk, FreshNeed, RecordRef, Refs,
    SpaceAccessError, SpaceError, SpaceRole, TenantError, TokenGrant, TokenIdentity, Write,
    WriteOperation, check_personal_token_space,
};
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RouteCall, claim_write,
};
use lorebay_types::{Secret, sha256_hex, unix_millis};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DbErr, Set, SqlErr};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::caller_resolver::{VerifierParts, map_verification_refusal};
use crate::token_verifier::Verified;

use super::access::{AccessError, active_linked_person, lock_account_link, reads_only};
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
    write
        .begin_operation(caller, WriteOperation::CreateToken, CallTarget::None)
        .await??;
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
    let created = create_new(state, write, caller, (input, keyed), (owner, read_only)).await?;
    let row = &created.row;
    let Claim::Fresh(claim) = claim else {
        return Err(anyhow::anyhow!("Missing token write claim").into());
    };
    claim
        .record(
            write.transaction(),
            &RecordedOutcome {
                status: 201,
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
            let repo = PersonalTokenRepository::builder()
                .connection(write.transaction())
                .build();
            let row = repo
                .owned(owner, target)
                .await?
                .ok_or(TenantError::NotFound)?;
            if row.ended_at.is_some() {
                write.finish_without_record();
                return Ok(row);
            }
            let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
            let row = repo
                .end(&[row.id], now, "revoked", None)
                .await?
                .pop()
                .ok_or(TenantError::NotFound)?;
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

fn record(write: &mut Write<'_>, caller: &Caller, operation: WriteOperation, row: &Model) {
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

fn validate(input: &NewToken, name_length: usize) -> Result<i64, PersonalTokenError> {
    if input.name.is_empty()
        || input.name.len() > name_length
        || !input
            .name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err(PersonalTokenError::Invalid("name"));
    }
    match input.expires.as_str() {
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

pub(crate) async fn verify(
    parts: &VerifierParts,
    bearer: &Secret<String>,
) -> anyhow::Result<Option<Verified>> {
    use super::access::linked_person;
    use super::access::save_use;
    use super::account_deletion::refuse_inactive_account;
    use crate::token_verifier::PERSONAL_TOKEN_METHOD;
    use lorebay_database::begin_read;
    use lorebay_types::Surface;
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
    let person = match linked_person(&tx, row.account_id, &row.tenant_id.to_string()).await {
        Ok(person) => person,
        Err(error) => return map_verification_refusal(error),
    };
    if person.is_none_or(|person| person.id != row.person_id.to_string()) {
        return Ok(None);
    }
    let token = identity(&row)?;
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

async fn lock_owner(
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

async fn create_new(
    state: &AuthState,
    write: &mut Write<'_>,
    caller: &Caller,
    (input, keyed): (&NewToken, &KeyedWrite),
    (owner, read_only): ((Uuid, Uuid), bool),
) -> Result<CreatedToken, PersonalTokenError> {
    let days = validate(input, state.settings.token_name_length)?;
    if input.can == TokenGrant::ReadWrite && read_only {
        return Err(PersonalTokenError::ViewerReadOnly);
    }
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
    state
        .library
        .require_fresh_sign_in(
            write.transaction(),
            caller,
            FreshAsk {
                need: FreshNeed::Write(keyed),
                action: FreshAction {
                    operation: "create_token",
                    step: "step.create_token",
                    target: &input.name,
                },
            },
        )
        .await
        .map_err(|e| match e.downcast::<CallerError>() {
            Ok(e) => PersonalTokenError::Caller(e),
            Err(e) => e.into(),
        })?;
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    let repo = PersonalTokenRepository::builder()
        .connection(write.transaction())
        .build();
    let removed = repo.remove_expired_name(owner, &input.name, now).await?;
    if repo.by_name(owner, &input.name).await?.is_some() {
        return Err(PersonalTokenError::NameTaken);
    }
    let secret = Secret::from(format!("lbt_{}.{}", owner.1, new_refresh_token()?.expose()));
    let model = token_model(caller, owner, input, (now, days, space), &secret)?;
    let row = repo.insert(model).await.map_err(token_insert_error)?;
    if let Some(removed) = removed {
        record(
            write,
            caller,
            WriteOperation::DeleteExpiredSignIns,
            &removed,
        );
    }
    Ok(CreatedToken {
        row,
        secret: Some(secret),
    })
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
    })
}

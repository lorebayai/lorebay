use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_core::{
    AccountCall, ActorChannel, Event, OperationWriteRecord, RecordRef, Refs, TenantError,
    WriteOperation, WriteScope, lock_tenant_for_person_change,
};
use lorebay_database::DatabaseTimeout;
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyKey, KeyedWrite, RateLimitReservation,
    RecordedOutcome, RequestDigest, RouteCall, claim_write,
};
use lorebay_types::{HashKey, Secret, sha256_hex};
use sea_orm::{DatabaseTransaction, Set};
use serde_json::{Map, json};
use thiserror::Error;
use tokio::time::{Instant, sleep_until, timeout_at};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SetupLinkError;
use super::accept::lock_account;
use super::read::{live_tenant, matches_address};
use crate::AuthState;
use crate::domain::account_deletion::account_is_live_in;
use crate::domain::people_admin::rollback;
use crate::domain::primary_key;
use crate::entity::{account, setup_link, setup_link_confirm};
use crate::rate_limit::{
    CONFIRM_LINK_ACCOUNT_PREFIX, CONFIRM_LINK_TARGET_PREFIX, EMAIL_ADDRESS_PREFIX, RateLimitError,
};
use crate::repository::{
    setup_link::SetupLinkRepository, setup_link_confirm::SetupLinkConfirmRepository,
};

const CONFIRM_CODE_LABEL: &str = "setup-link-confirm";
const CONFIRM_LINK_LIFETIME: Duration = Duration::from_secs(24 * 3600);
const CONFIRM_LINK_EVENT: &str = "setup_links.confirm_link";
const OPERATION: WriteOperation = WriteOperation::CreateConfirmLink;

pub(crate) const CONFIRM_LINK_ROUTE: &str = "/me/setup-links/{link}/confirm-links";

#[derive(Debug, Error)]
pub(crate) enum ConfirmLinkError {
    #[error(transparent)]
    RateLimit(#[from] RateLimitError),
    #[error(transparent)]
    Setup(#[from] SetupLinkError),
}

pub(crate) async fn create_confirm_link(
    state: &AuthState,
    account_id: Uuid,
    link: Uuid,
    key: Option<IdempotencyKey>,
) -> Result<(), ConfirmLinkError> {
    let keyed = key
        .map(|key| keyed_confirm(state, account_id, link, key))
        .transpose()?;
    let tx = state
        .database
        .begin_write()
        .await
        .map_err(SetupLinkError::from)?;
    let deadline = Instant::now() + state.database.write_time();
    let state = state.clone();
    // Let rollback and reservation release finish even if the request goes away.
    let write = tokio::spawn(async move {
        write_confirm(&state, tx, account_id, (link, keyed.as_ref()), deadline).await
    });
    let outcome = timeout_at(deadline, write).await;
    // Both an eligible link and a no-op get the full write window.
    sleep_until(deadline).await;
    outcome
        .map_err(|_| confirm_timeout())?
        .map_err(|error| SetupLinkError::Internal(error.into()))?
}

fn confirm_timeout() -> ConfirmLinkError {
    SetupLinkError::Internal(DatabaseTimeout.into()).into()
}

fn keyed_confirm(
    state: &AuthState,
    account_id: Uuid,
    link: Uuid,
    key: IdempotencyKey,
) -> Result<KeyedWrite, SetupLinkError> {
    let call = RouteCall::builder()
        .method(Method::POST.as_str())
        .route("/v1/me/setup-links/{link}/confirm-links")
        .object_ids(vec![link])
        .build();
    let digest = RequestDigest::route_only(&call).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

async fn write_confirm(
    state: &AuthState,
    tx: DatabaseTransaction,
    account_id: Uuid,
    target: (Uuid, Option<&KeyedWrite>),
    deadline: Instant,
) -> Result<(), ConfirmLinkError> {
    let mut reservations = Vec::new();
    let result = timeout_at(
        deadline,
        prepare_confirm(state, &tx, account_id, target, &mut reservations),
    )
    .await
    .unwrap_or_else(|_| Err(confirm_timeout()));
    let result = result.and_then(|records| {
        if Instant::now() >= deadline {
            Err(confirm_timeout())
        } else {
            Ok(records)
        }
    });
    let outcome = match result {
        Ok(Some(records)) => state
            .library
            .finish_write(tx, &records, None)
            .await
            .map_err(SetupLinkError::from)
            .map_err(ConfirmLinkError::from),
        Ok(None) => {
            rollback(tx, "confirm link replay").await;
            Ok(())
        }
        Err(error) => {
            rollback(tx, "confirm link").await;
            Err(error)
        }
    };
    if outcome.is_err() {
        for reservation in reservations {
            if let Err(error) = state
                .identity
                .rate_limits
                .release_reservation(reservation)
                .await
            {
                tracing::warn!(%error, "could not release confirm link attempt");
            }
        }
    }
    outcome
}

async fn prepare_confirm(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    (link, keyed): (Uuid, Option<&KeyedWrite>),
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<Option<Vec<OperationWriteRecord>>, ConfirmLinkError> {
    let call = AccountCall::builder()
        .account_id(account_id)
        .operation(OPERATION)
        .channel(ActorChannel::Web)
        .build();
    state
        .library
        .allow_account_call(tx, &call)
        .await
        .map_err(SetupLinkError::from)?
        .map_err(SetupLinkError::from)?;
    let claim = match keyed {
        Some(keyed) => Some(claim_write(tx, keyed).await.map_err(SetupLinkError::from)?),
        None => None,
    };
    let account = lock_account(tx, account_id).await?;
    let run = match claim {
        Some(Claim::Recorded(_)) => return Ok(None),
        Some(Claim::Fresh(run)) => Some(run),
        None => None,
    };
    state
        .library
        .allow_account_write(tx, account_id, OPERATION)
        .await
        .map_err(SetupLinkError::from)?
        .map_err(SetupLinkError::from)?;
    let identity = &state.identity;
    for (prefix, id) in [
        (CONFIRM_LINK_ACCOUNT_PREFIX, account_id),
        (CONFIRM_LINK_TARGET_PREFIX, link),
    ] {
        let key = identity.hash_key.limiter_key(prefix, &id.to_string());
        identity
            .sign_up_window
            .reserve(identity.rate_limits.as_ref(), tx, &key, reservations)
            .await?;
    }
    let mut records = Vec::new();
    if let Some(link) = eligible_link(state, tx, &account, link).await?
        && reserve_address_email(state, tx, &link, reservations).await?
    {
        records.push(record_confirm(state, tx, account_id, link).await?);
    }
    record_done(tx, run).await?;
    Ok(Some(records))
}

async fn record_done(
    tx: &DatabaseTransaction,
    run: Option<FreshRun>,
) -> Result<(), SetupLinkError> {
    if let Some(run) = run {
        let outcome = RecordedOutcome::builder()
            .status(StatusCode::OK.as_u16())
            .result_ids(Vec::new())
            .build();
        run.record(tx, &outcome).await?;
    }
    Ok(())
}

async fn eligible_link(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account: &account::Model,
    id: Uuid,
) -> Result<Option<setup_link::Model>, SetupLinkError> {
    let links = SetupLinkRepository { connection: tx };
    let Some(found) = links.by_id(id).await? else {
        return Ok(None);
    };
    match lock_tenant_for_person_change(tx, &found.tenant_id.to_string()).await {
        Ok(_) => {}
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(anyhow::Error::from(error).into()),
    }
    Ok(links
        .lock_in_tenant(found.tenant_id, id)
        .await?
        .filter(|link| {
            confirmable(link, DateTime::<Utc>::from(state.clock.now()))
                && !matches_address(state, link, account)
        }))
}

/// Counts one email toward the day's limit of the link's address; `false` once it is reached.
async fn reserve_address_email(
    state: &AuthState,
    tx: &DatabaseTransaction,
    link: &setup_link::Model,
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<bool, ConfirmLinkError> {
    // The table's check keeps `email_key` set wherever `email` is.
    let email_key = link.email_key.as_deref().ok_or_else(|| {
        SetupLinkError::Internal(anyhow!("setup link has an email without its key"))
    })?;
    let identity = &state.identity;
    let key = identity
        .hash_key
        .limiter_key(EMAIL_ADDRESS_PREFIX, email_key);
    let reserved = identity
        .email_address_window
        .reserve(identity.rate_limits.as_ref(), tx, &key, reservations)
        .await;
    match reserved {
        Ok(()) => Ok(true),
        Err(RateLimitError::Exceeded { .. }) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

async fn record_confirm(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    link: setup_link::Model,
) -> Result<OperationWriteRecord, SetupLinkError> {
    let id = primary_key();
    let now = DateTime::<Utc>::from(state.clock.now());
    let code = derive_confirm_code(&state.identity.hash_key, id);
    let expires_at = now + CONFIRM_LINK_LIFETIME;
    SetupLinkConfirmRepository { connection: tx }
        .insert(setup_link_confirm::ActiveModel {
            id: Set(id),
            tenant_id: Set(link.tenant_id),
            setup_link_id: Set(link.id),
            account_id: Set(account_id),
            code_hash: Set(sha256_hex(code.expose())),
            expires_at: Set(expires_at.fixed_offset()),
            used_at: Set(None),
            created_at: Set(now.fixed_offset()),
            updated_at: Set(now.fixed_offset()),
        })
        .await?;
    let refs = Refs::builder()
        .record(Some(
            RecordRef::builder()
                .kind("setup_link_confirm")
                .id(id)
                .build(),
        ))
        .outermost(Some(
            RecordRef::builder().kind("setup_link").id(link.id).build(),
        ))
        .build();
    let event = Event::builder()
        .id(primary_key())
        .kind(CONFIRM_LINK_EVENT)
        .schema_version(1_i16)
        .operation("CreateConfirmLink")
        .occurred_at(now)
        .tenant_id(Some(link.tenant_id))
        .refs(refs.clone())
        .metadata(Map::from_iter([
            ("expires_at".into(), json!(expires_at)),
            ("setup_link_id".into(), json!(link.id)),
            ("tenant_id".into(), json!(link.tenant_id)),
        ]))
        .build();
    state
        .library
        .events()
        .append(tx, &[event])
        .await
        .map_err(anyhow::Error::from)?;
    Ok(OperationWriteRecord::builder()
        .operation(OPERATION)
        .scope(WriteScope::Tenant(link.tenant_id.to_string()))
        .caller(None)
        .space_id(None)
        .refs(vec![refs])
        .build())
}

fn derive_confirm_code(key: &HashKey, id: Uuid) -> Secret<String> {
    Secret::from(key.keyed_hash(CONFIRM_CODE_LABEL, &id.to_string()))
}

fn confirmable(link: &setup_link::Model, now: DateTime<Utc>) -> bool {
    link.email.is_some()
        && link.signed_up_account_id.is_none()
        && link.used_at.is_none()
        && link.expires_at > now
}

pub(super) fn confirm_is_live(
    confirm: &setup_link_confirm::Model,
    link: &setup_link::Model,
    now: DateTime<Utc>,
) -> bool {
    confirm.used_at.is_none() && confirm.expires_at > now && confirmable(link, now)
}

/// Resolves the recorded recipient of a confirm-link event.
pub async fn confirm_link_email_in(
    tx: &DatabaseTransaction,
    id: Uuid,
) -> anyhow::Result<Option<String>> {
    Ok(SetupLinkConfirmRepository { connection: tx }
        .by_id_with_link(id)
        .await?
        .and_then(|(_, link)| link.email))
}

/// The current facts and transient code needed to build an owed confirm email.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConfirmLinkSend {
    /// The account that asked for the link.
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub org: String,
    pub setup_link_id: Uuid,
    pub code: Secret<String>,
}

/// Rechecks whether the addressed email is still owed in the supplied snapshot.
pub async fn confirm_link_send_in(
    tx: &DatabaseTransaction,
    key: &HashKey,
    id: Uuid,
    now: SystemTime,
) -> anyhow::Result<Option<ConfirmLinkSend>> {
    let Some((confirm, link)) = (SetupLinkConfirmRepository { connection: tx })
        .by_id_with_link(id)
        .await?
    else {
        return Ok(None);
    };
    if !confirm_is_live(&confirm, &link, DateTime::<Utc>::from(now))
        || !account_is_live_in(tx, confirm.account_id).await?
    {
        return Ok(None);
    }
    let tenant = match live_tenant(tx, &link.tenant_id.to_string()).await {
        Ok(tenant) => tenant,
        Err(SetupLinkError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(Some(
        ConfirmLinkSend::builder()
            .account_id(confirm.account_id)
            .tenant_id(link.tenant_id)
            .org(tenant.name)
            .setup_link_id(link.id)
            .code(derive_confirm_code(key, confirm.id))
            .build(),
    ))
}

use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, claim_write,
};
use std::net::IpAddr;
use std::slice::from_ref;

use anyhow::anyhow;
use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    CallTarget, Caller, CallerError, NamespaceIdentity, OverLimit, RecordRef, Refs, Tenant,
    TenantError, Write, WriteOperation, check_length, resolve_tenant, tenants_by_id,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::ApiTime;
use lorebay_messages::{Locale, Message, message};
use lorebay_types::{Secret, sha256_hex, unix_millis};
use sea_orm::{DatabaseTransaction, DbErr, Set, SqlErr, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{
    AccessError, account_has_active_person, active_account_namespaces, active_linked_person,
    linked_person, lock_account_link,
};
use super::account_deletion::refuse_inactive_account;
use super::authorization::CLI_CLIENT_ID;
use super::cli_step::{decide_step, step_question};
use super::person_sign_in::{LoginError, Tokens, create_sign_in, new_refresh_token};
use super::write::{PreparedWrite, finish_write};
use super::{CLI_CODE_PATH, primary_key};
use crate::caller::SignedInAccount;
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::device_sign_in_request::{ActiveModel, Model};
use crate::entity::{account, account_person};
use crate::rate_limit::{
    DEVICE_SIGN_IN_PREFIX, DEVICE_VERIFICATION_PREFIX, RateLimitError, check_rate_limit,
    precheck_rate_limit,
};
use crate::repository::account::AccountRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::{AuthState, FreshCaller, messages};

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeviceDecision {
    Approve,
    Decline,
}

#[derive(Debug, Error)]
pub(crate) enum DeviceError {
    #[error("The request was declined")]
    AccessDenied,
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error("This sign-in link was already used.")]
    AlreadyUsed,
    #[error("Authorization is pending")]
    AuthorizationPending,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Device name is too long")]
    DeviceNameTooLong(OverLimit),
    #[error("The request has expired")]
    ExpiredToken,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Only the built-in CLI client may request device sign-in")]
    InvalidClient,
    #[error("Invalid device name")]
    InvalidDeviceName,
    #[error("Invalid device code")]
    InvalidGrant,
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error("Unknown, expired or already decided user code")]
    InvalidUserCode,
    #[error(transparent)]
    Login(#[from] LoginError),
    #[error("Namespace was not found")]
    NamespaceNotFound,
    #[error("{}", self.message().english())]
    NamespaceRequired,
    #[error("{}", self.message().english())]
    NamespaceUnexpected,
    #[error(transparent)]
    RateLimit(#[from] RateLimitError),
    #[error("Poll less frequently")]
    SlowDown,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

impl DeviceError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Idempotency(error) => error.message(),
            Self::NamespaceRequired => {
                message!(messages, "auth-validation-failed-namespace-required")
            }
            Self::NamespaceUnexpected => {
                message!(messages, "auth-validation-failed-namespace-unexpected")
            }
            Self::Tenant(error) => error.message(),
            Self::AccessDenied
            | Self::AccountDeleted
            | Self::AlreadyUsed
            | Self::AuthorizationPending
            | Self::Database(_)
            | Self::DeviceNameTooLong(_)
            | Self::ExpiredToken
            | Self::Internal(_)
            | Self::InvalidClient
            | Self::InvalidDeviceName
            | Self::InvalidGrant
            | Self::InvalidTarget
            | Self::InvalidUserCode
            | Self::Login(_)
            | Self::NamespaceNotFound
            | Self::RateLimit(_)
            | Self::SlowDown
            | Self::Unauthorized => Message::default(),
        }
    }
}

impl From<AccessError> for DeviceError {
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
pub(crate) struct DeviceCodes {
    pub device_code: Secret<String>,
    pub user_code: Secret<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceDetails {
    pub user_code: Secret<String>,
    pub device_name: String,
    pub expires_at: ApiTime,
    pub target: DeviceTarget,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceStep {
    pub question: String,
    pub action: String,
    pub confirmed: String,
    pub target: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum DeviceTarget {
    Namespaces(Vec<NamespaceIdentity>),
    Step(DeviceStep),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceVerification {
    pub user_code: Secret<String>,
    pub address: IpAddr,
    #[builder(default = None)]
    pub namespace: Option<String>,
    #[builder(default = false)]
    pub namespace_supplied: bool,
}

pub(crate) fn verification_uris(
    state: &AuthState,
    code: &Secret<String>,
) -> (String, Secret<String>) {
    let uri = format!(
        "{}{CLI_CODE_PATH}",
        state.bases.web.as_str().trim_end_matches('/')
    );
    let complete = format!("{uri}?code={}", code.expose()).into();
    (uri, complete)
}

pub(super) async fn check_device_code_limit(
    state: &AuthState,
    address: IpAddr,
) -> Result<(), RateLimitError> {
    check_rate_limit(
        state.identity.rate_limits.as_ref(),
        &state
            .identity
            .address_limit_key(DEVICE_SIGN_IN_PREFIX, address),
        &state.identity.settings.device_window,
    )
    .await
}

pub(crate) async fn request_device_code(
    state: &AuthState,
    database: &Database,
    address: IpAddr,
    client_id: &str,
    device_name: Option<&str>,
) -> Result<DeviceCodes, DeviceError> {
    check_device_code_limit(state, address).await?;
    require_cli(client_id)?;
    let device_name = normalize_device_name(device_name, state.library.settings().core.texts.name)?;
    let transaction = database.begin_write().await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let codes = mint_device_codes(
        &transaction,
        ActiveModel {
            id: Set(primary_key()),
            device_name: Set(device_name),
            account_id: Set(None),
            tenant_id: Set(None),
            created_at: Set(stored_time(now)?),
            expires_at: Set(stored_time(
                now + state.settings.device.code.as_secs() as i64 * MILLIS_PER_SECOND,
            )?),
            poll_interval_seconds: Set(state.settings.device.poll.as_secs() as i64),
            fresh_challenge: Set(None),
            ..Default::default()
        },
        state.settings.device_code_tries,
    )
    .await?;
    database.commit_write(transaction).await?;
    Ok(codes)
}

pub(super) async fn mint_device_codes(
    transaction: &DatabaseTransaction,
    row: ActiveModel,
    tries: usize,
) -> Result<DeviceCodes, DeviceError> {
    for _ in 0..tries {
        let codes = DeviceCodes::builder()
            .device_code(new_refresh_token()?)
            .user_code(new_user_code()?)
            .build();
        let model = ActiveModel {
            device_code_hash: Set(sha256_hex(codes.device_code.expose())),
            user_code_hash: Set(sha256_hex(normalize_user_code(&codes.user_code).expose())),
            status: Set(DeviceStatus::Pending.as_str().to_owned()),
            last_polled_at: Set(None),
            ..row.clone()
        };
        let attempt = transaction.begin().await?;
        let inserted = DeviceSignInRequestRepository::builder()
            .connection(&attempt)
            .build()
            .insert(model)
            .await;
        match inserted {
            Ok(_) => {
                attempt.commit().await?;
                return Ok(codes);
            }
            Err(error) if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                attempt.rollback().await?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(anyhow!("could not allocate a unique device sign-in code").into())
}

pub(crate) async fn read_device_request(
    state: &AuthState,
    caller: &SignedInAccount,
    input: DeviceVerification,
    locale: Locale,
) -> Result<DeviceDetails, DeviceError> {
    let key = state
        .identity
        .address_limit_key(DEVICE_VERIFICATION_PREFIX, input.address);
    precheck_rate_limit(state.identity.rate_limits.as_ref(), &key).await?;
    let normalized = normalize_user_code(&input.user_code);
    let result = read_device_target(state, caller, &normalized, locale).await;
    count_wrong_code(state, input.address, &result).await?;
    let (row, target) = result?;
    Ok(DeviceDetails::builder()
        .user_code(display_user_code(&normalized))
        .device_name(row.device_name)
        .expires_at(ApiTime(row.expires_at.to_utc()))
        .target(target)
        .build())
}

async fn read_device_target(
    state: &AuthState,
    caller: &SignedInAccount,
    normalized: &Secret<String>,
    locale: Locale,
) -> Result<(Model, DeviceTarget), DeviceError> {
    let database = state.database.connection();
    let row = DeviceSignInRequestRepository::builder()
        .connection(database)
        .build()
        .read_by_user_hash(&sha256_hex(normalized.expose()))
        .await?;
    if let Some(row) = row
        .as_ref()
        .filter(|row| row.fresh_challenge.is_some() && row.account_id == Some(caller.account_id))
    {
        if is_approved_or_used(&row.status) {
            return Err(DeviceError::AlreadyUsed);
        }
        if row.status != DeviceStatus::Pending.as_str() {
            return Err(DeviceError::InvalidUserCode);
        }
        let step = step_question(state, row, caller.account_id, locale)?;
        return Ok((row.clone(), DeviceTarget::Step(step)));
    }
    if !FreshCaller::from(caller)
        .is_fresh_for_cli_code(state, None)
        .await?
    {
        return Err(CallerError::FreshSignInRequired { challenge: None }.into());
    }
    if row.as_ref().is_some_and(|row| {
        row.fresh_challenge.is_none()
            && row.account_id == Some(caller.account_id)
            && is_approved_or_used(&row.status)
    }) {
        return Err(DeviceError::AlreadyUsed);
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let row = row
        .filter(|row| {
            row.fresh_challenge.is_none()
                && wire_time(row.expires_at) > now
                && row.status == DeviceStatus::Pending.as_str()
        })
        .ok_or(DeviceError::InvalidUserCode)?;
    let read_tx = begin_read(database).await?;
    let namespaces = active_account_namespaces(&read_tx, caller.account_id)
        .await?
        .into_iter()
        .map(|namespace| NamespaceIdentity::new(namespace.kind, namespace.tenant))
        .collect();
    read_tx.commit().await?;
    Ok((row, DeviceTarget::Namespaces(namespaces)))
}

pub(crate) async fn decide_device_request(
    state: &AuthState,
    person: &SignedInAccount,
    input: DeviceVerification,
    decision: DeviceDecision,
    idempotency_key: Option<IdempotencyKey>,
) -> Result<(), DeviceError> {
    let row = DeviceSignInRequestRepository::builder()
        .connection(state.database.connection())
        .build()
        .read_by_user_hash(&sha256_hex(normalize_user_code(&input.user_code).expose()))
        .await?;
    if let Some(row) =
        row.filter(|row| row.fresh_challenge.is_some() && row.account_id == Some(person.account_id))
    {
        let key = state
            .identity
            .address_limit_key(DEVICE_VERIFICATION_PREFIX, input.address);
        precheck_rate_limit(state.identity.rate_limits.as_ref(), &key).await?;
        let result = decide_step(state, person, &input, decision, row).await;
        count_wrong_code(state, input.address, &result).await?;
        return result;
    }
    let account_id = person.account_id;
    let caller = device_decision_caller(state, account_id, &input, decision).await?;
    // A key binds the namespace the request resolved to, under whichever name it arrived.
    let bound = (input.namespace.is_some() || matches!(decision, DeviceDecision::Approve))
        .then(|| require_stored_id(&caller.tenant_id))
        .transpose()?;
    let (row_id, keyed) = device_decision_claim(
        state,
        (account_id, bound),
        &input,
        (decision, idempotency_key),
    )
    .await?;
    let result = run_device_decision(
        state,
        &caller,
        (row_id, FreshCaller::from(person)),
        (&input, decision, keyed.as_ref()),
    )
    .await;
    count_wrong_code(state, input.address, &result).await?;
    result
}

async fn count_wrong_code<T: Sync>(
    state: &AuthState,
    address: IpAddr,
    result: &Result<T, DeviceError>,
) -> Result<(), DeviceError> {
    if matches!(result, Err(DeviceError::InvalidUserCode)) {
        let key = state
            .identity
            .address_limit_key(DEVICE_VERIFICATION_PREFIX, address);
        check_rate_limit(
            state.identity.rate_limits.as_ref(),
            &key,
            &state.identity.settings.device_verification_window,
        )
        .await?;
    }
    Ok(())
}

async fn device_decision_caller(
    state: &AuthState,
    account_id: Uuid,
    input: &DeviceVerification,
    decision: DeviceDecision,
) -> Result<Caller, DeviceError> {
    let read = begin_read(state.database.connection()).await?;
    let namespaces = active_account_namespaces(&read, account_id).await?;
    let named = match input.namespace.as_deref() {
        Some(reference) => match resolve_tenant(&read, reference).await {
            Ok(tenant) => Some(tenant.id),
            Err(TenantError::NotFound) => return Err(DeviceError::NamespaceNotFound),
            Err(error) => return Err(error.into()),
        },
        None => None,
    };
    read.commit().await?;
    let target = if let Some(tenant_id) = named {
        namespaces
            .into_iter()
            .find(|namespace| namespace.tenant.id == tenant_id)
            .ok_or(DeviceError::NamespaceNotFound)?
    } else {
        if matches!(decision, DeviceDecision::Approve) && namespaces.len() > 1 {
            return Err(DeviceError::NamespaceRequired);
        }
        namespaces
            .into_iter()
            .next()
            .ok_or(DeviceError::Unauthorized)?
    };
    let lib_caller = Caller::builder()
        .account_id(Some(account_id.to_string()))
        .tenant_id(target.tenant.id)
        .person_id(target.person_id)
        .tenant_kind(target.kind)
        .org_role(target.org_role)
        .agent(None)
        .agent_sign_in_id(None)
        .build();
    Ok(lib_caller)
}

async fn device_decision_claim(
    state: &AuthState,
    (account_id, tenant_id): (Uuid, Option<Uuid>),
    input: &DeviceVerification,
    (decision, idempotency_key): (DeviceDecision, Option<IdempotencyKey>),
) -> Result<(Option<Uuid>, Option<KeyedWrite>), DeviceError> {
    let Some(key) = idempotency_key else {
        return Ok((None, None));
    };
    let read = begin_read(state.database.connection()).await?;
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let row_id = {
        let row = DeviceSignInRequestRepository::builder()
            .connection(&read)
            .build()
            .read_by_user_hash(&sha256_hex(normalize_user_code(&input.user_code).expose()))
            .await?;
        match row.filter(|row| row.fresh_challenge.is_none() && wire_time(row.expires_at) > now) {
            Some(row) => row.id,
            None => {
                read.rollback().await?;
                check_rate_limit(
                    state.identity.rate_limits.as_ref(),
                    &state
                        .identity
                        .address_limit_key(DEVICE_VERIFICATION_PREFIX, input.address),
                    &state.identity.settings.device_verification_window,
                )
                .await?;
                return Err(DeviceError::InvalidUserCode);
            }
        }
    };
    read.commit().await?;
    let keyed = {
        let call = RouteCall::builder()
            .method("POST")
            .route("/v1/me/device-requests/{user_code}")
            .tenant_id(tenant_id)
            .object_ids([row_id])
            .build();
        let request = serde_json::json!({ "decision": decision });
        let digest = RequestDigest::of(&call, &request).map_err(anyhow::Error::from)?;
        Ok::<_, DeviceError>(
            KeyedWrite::builder()
                .caller(IdempotencyCaller::Account(account_id))
                .key(key)
                .call(call)
                .digest(digest)
                .received_at(state.clock.now())
                .build(),
        )
    }?;
    Ok((Some(row_id), Some(keyed)))
}

async fn run_device_decision(
    state: &AuthState,
    caller: &Caller,
    (row_id, browser): (Option<Uuid>, FreshCaller),
    (input, decision, keyed): (&DeviceVerification, DeviceDecision, Option<&KeyedWrite>),
) -> Result<(), DeviceError> {
    let transaction = state.database.begin_write().await?;
    let claim = match keyed {
        Some(keyed) => Some(claim_write(&transaction, keyed).await),
        None => None,
    };
    if matches!(claim, Some(Ok(Claim::Recorded(_)))) {
        transaction.rollback().await?;
        authorize_device_repeat(state, caller, browser.account_id, decision).await?;
        return Ok(());
    }
    let key = state
        .identity
        .address_limit_key(DEVICE_VERIFICATION_PREFIX, input.address);
    let outcome = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            let run = match claim.transpose()? {
                Some(Claim::Fresh(run)) => Some(run),
                _ => None,
            };
            precheck_rate_limit(state.identity.rate_limits.as_ref(), &key).await?;
            let id =
                write_device_decision(write, state, caller, (row_id, browser), (input, decision))
                    .await?;
            if let Some(run) = run {
                run.record(
                    write.transaction(),
                    &RecordedOutcome {
                        status: 200_u16,
                        result_ids: vec![id],
                        erasure_entry_id: None,
                    },
                )
                .await?;
            }
            Ok::<_, DeviceError>(())
        })
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, transaction, outcome, "device decision").await
}

async fn write_device_decision(
    write: &mut Write<'_>,
    state: &AuthState,
    caller: &Caller,
    (resolved, browser): (Option<Uuid>, FreshCaller),
    (input, decision): (&DeviceVerification, DeviceDecision),
) -> Result<Uuid, DeviceError> {
    write
        .begin_operation(caller, WriteOperation::CreateCliSignIn, CallTarget::None)
        .await?
        .map_err(TenantError::from)?;
    let transaction = write.transaction();
    let link = lock_device_decision(state, transaction, caller, browser).await?;
    let repository = DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build();
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let row = repository
        .by_user_hash(&sha256_hex(normalize_user_code(&input.user_code).expose()))
        .await?
        .filter(|row| row.fresh_challenge.is_none() && resolved.is_none_or(|id| id == row.id))
        .ok_or(DeviceError::InvalidUserCode)?;
    if row.account_id == Some(browser.account_id) && is_approved_or_used(&row.status) {
        return Err(DeviceError::AlreadyUsed);
    }
    if wire_time(row.expires_at) <= now || row.status != DeviceStatus::Pending.as_str() {
        return Err(DeviceError::InvalidUserCode);
    }
    let row_id = row.id;
    let mut model: ActiveModel = row.into();
    let status = match decision {
        DeviceDecision::Approve => {
            active_linked_person(transaction, &caller.tenant_id, link)
                .await?
                .ok_or(LoginError::Unauthorized)?;
            model.account_id = Set(Some(browser.account_id));
            model.tenant_id = Set(Some(require_stored_id(&caller.tenant_id)?));
            DeviceStatus::Approved
        }
        DeviceDecision::Decline => DeviceStatus::Declined,
    };
    model.status = Set(status.as_str().to_owned());
    repository.update(model).await?;
    write.record(
        WriteOperation::CreateCliSignIn,
        &caller.tenant_id,
        vec![
            Refs::builder()
                .record(Some(
                    RecordRef::builder()
                        .kind("device_request")
                        .id(row_id)
                        .build(),
                ))
                .build(),
        ],
    );
    Ok(row_id)
}

pub(crate) async fn exchange_device_code(
    state: &AuthState,
    database: &Database,
    client_id: &str,
    device_code: &Secret<String>,
    target_tenant: Option<&str>,
) -> Result<(Tokens, Tenant), DeviceError> {
    require_cli(client_id)?;
    let transaction = database.begin_write().await?;
    let repository = DeviceSignInRequestRepository::builder()
        .connection(&transaction)
        .build();
    let row = lock_device_request(state, &transaction, &sha256_hex(device_code.expose())).await?;
    if row.status == DeviceStatus::Used.as_str() {
        return Err(DeviceError::InvalidGrant);
    }
    if let (Some(target), Some(bound)) = (target_tenant, row.tenant_id)
        && bound.to_string() != target
    {
        return Err(DeviceError::InvalidTarget);
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    if let Some(poll) = device_poll(&row, now)? {
        let interval = row.poll_interval_seconds;
        let mut model: ActiveModel = row.into();
        model.last_polled_at = Set(Some(stored_time(now)?));
        if matches!(poll, DeviceError::SlowDown) {
            model.poll_interval_seconds = Set(interval.saturating_add(SLOW_DOWN_SECONDS));
        }
        repository.update(model).await?;
        database.commit_write(transaction).await?;
        return Err(poll);
    }
    let tokens = complete_device_request(state, &transaction, &row, target_tenant).await?;
    let mut model: ActiveModel = row.into();
    model.status = Set(DeviceStatus::Used.as_str().to_owned());
    repository.update(model).await?;
    database.commit_write(transaction).await?;
    Ok(tokens)
}

pub(crate) async fn cancel_device_code(
    state: &AuthState,
    client_id: &str,
    device_code: &Secret<String>,
) -> Result<(), DeviceError> {
    require_cli(client_id)?;
    let transaction = state.database.begin_write().await?;
    let hash = sha256_hex(device_code.expose());
    match lock_device_request(state, &transaction, &hash).await {
        Ok(row)
            if row.fresh_challenge.is_none()
                && (row.status == DeviceStatus::Pending.as_str()
                    || row.status == DeviceStatus::Approved.as_str()) =>
        {
            let mut model: ActiveModel = row.into();
            model.status = Set(DeviceStatus::Declined.as_str().to_owned());
            model.account_id = Set(None);
            model.tenant_id = Set(None);
            DeviceSignInRequestRepository::builder()
                .connection(&transaction)
                .build()
                .update(model)
                .await?;
            state.database.commit_write(transaction).await?;
        }
        Ok(_) | Err(DeviceError::InvalidGrant) => drop(transaction.rollback().await),
        Err(error) => return Err(error),
    }
    Ok(())
}

pub(super) fn is_approved_or_used(status: &str) -> bool {
    status == DeviceStatus::Approved.as_str() || status == DeviceStatus::Used.as_str()
}

pub(crate) async fn delete_approved_device_requests(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    through: Option<DateTime<FixedOffset>>,
) -> Result<(), DbErr> {
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_sign_in_requests_by_account(account_id, DeviceStatus::Approved.as_str(), through)
        .await
}

pub(super) const CLI_DEVICE_NAME: &str = "Command line on an unnamed computer";
const MILLIS_PER_SECOND: i64 = 1000;
const SLOW_DOWN_SECONDS: i64 = 5;
const USER_CODE_ALPHABET: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";
const USER_CODE_LENGTH: usize = 8;

#[derive(Clone, Copy, Debug)]
pub(super) enum DeviceStatus {
    Approved,
    Declined,
    Pending,
    Used,
}

impl DeviceStatus {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Declined => "declined",
            Self::Pending => "pending",
            Self::Used => "used",
        }
    }
}

impl TryFrom<&str> for DeviceStatus {
    type Error = anyhow::Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "approved" => Ok(Self::Approved),
            "declined" => Ok(Self::Declined),
            "pending" => Ok(Self::Pending),
            "used" => Ok(Self::Used),
            _ => Err(anyhow!("invalid stored device sign-in status")),
        }
    }
}

async fn complete_device_request(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    row: &Model,
    target_tenant: Option<&str>,
) -> Result<(Tokens, Tenant), DeviceError> {
    let account_id = row.account_id.as_ref().ok_or(DeviceError::InvalidGrant)?;
    let tenant_id = row
        .tenant_id
        .as_ref()
        .ok_or(DeviceError::InvalidGrant)?
        .to_string();
    if let Some(target) = target_tenant
        && tenant_id != target
    {
        return Err(DeviceError::InvalidTarget);
    }
    let person = linked_person(transaction, *account_id, &tenant_id)
        .await?
        .ok_or(DeviceError::InvalidGrant)?;
    let (_, tokens) =
        create_sign_in(state, transaction, *account_id, &person, &row.device_name).await?;
    let tenant = tenants_by_id(transaction, from_ref(&person.tenant_id))
        .await?
        .remove(&person.tenant_id)
        .ok_or(DeviceError::InvalidGrant)?;
    Ok((tokens, tenant))
}

fn require_cli(client_id: &str) -> Result<(), DeviceError> {
    if client_id != CLI_CLIENT_ID {
        return Err(DeviceError::InvalidClient);
    }
    Ok(())
}

fn normalize_device_name(raw: Option<&str>, limit: usize) -> Result<String, DeviceError> {
    let name = raw.unwrap_or_default().trim();
    if name.is_empty() {
        return Ok(CLI_DEVICE_NAME.to_owned());
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err(DeviceError::InvalidDeviceName);
    }
    check_length(name, limit).map_err(DeviceError::DeviceNameTooLong)?;
    Ok(name.to_owned())
}

fn normalize_user_code(code: &Secret<String>) -> Secret<String> {
    code.expose()
        .chars()
        .filter(|&char| char != '-' && !char.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
        .into()
}

fn display_user_code(normalized: &Secret<String>) -> Secret<String> {
    let normalized = normalized.expose();
    let middle = USER_CODE_LENGTH / 2;
    format!("{}-{}", &normalized[..middle], &normalized[middle..]).into()
}

fn new_user_code() -> Result<Secret<String>, DeviceError> {
    let mut code = String::with_capacity(USER_CODE_LENGTH);
    while code.len() < USER_CODE_LENGTH {
        let mut byte = [0];
        getrandom::fill(&mut byte).map_err(anyhow::Error::from)?;
        let limit = u8::MAX - u8::MAX % USER_CODE_ALPHABET.len() as u8;
        if byte[0] < limit {
            code.push(char::from(
                USER_CODE_ALPHABET[usize::from(byte[0]) % USER_CODE_ALPHABET.len()],
            ));
        }
    }
    Ok(display_user_code(&code.into()))
}

async fn lock_device_request(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    hash: &str,
) -> Result<Model, DeviceError> {
    let repository = DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build();
    let discovered = repository
        .read_by_device_hash(hash)
        .await?
        .filter(|row| row.fresh_challenge.is_none())
        .ok_or(DeviceError::InvalidGrant)?;
    let mut owner = discovered.account_id.zip(discovered.tenant_id);
    if owner.is_none() {
        // Rolling back the savepoint releases a stale discovery's request lock.
        let attempt = transaction.begin().await?;
        let row = DeviceSignInRequestRepository::builder()
            .connection(&attempt)
            .build()
            .by_device_hash(hash)
            .await?
            .ok_or(DeviceError::InvalidGrant)?;
        if row.account_id.is_none() {
            attempt.commit().await?;
            return Ok(row);
        }
        owner = row.account_id.zip(row.tenant_id);
        attempt.rollback().await?;
    }
    let (account, tenant) = owner.ok_or(DeviceError::InvalidGrant)?;
    lock_device_account(transaction, account)
        .await?
        .ok_or(DeviceError::InvalidGrant)?;
    if let Err(error) = lock_account_link(transaction, account, &tenant.to_string()).await {
        if matches!(error, AccessError::Tenant(TenantError::NotFound)) {
            let row = repository
                .read_by_device_hash(hash)
                .await?
                .ok_or(DeviceError::InvalidGrant)?;
            let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
            if device_poll(&row, now)?.is_none()
                && let Some((row_account, row_tenant)) = row.account_id.zip(row.tenant_id)
                && !account_has_active_person(transaction, row_account, row_tenant).await?
            {
                return Err(DeviceError::InvalidGrant);
            }
        }
        return Err(match error {
            AccessError::Unauthorized => DeviceError::InvalidGrant,
            other => other.into(),
        });
    }
    repository
        .by_device_hash(hash)
        .await?
        .filter(|row| row.account_id == Some(account) && row.tenant_id == Some(tenant))
        .ok_or(DeviceError::InvalidGrant)
}

async fn lock_device_decision(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    browser: FreshCaller,
) -> Result<Option<account_person::Model>, DeviceError> {
    lock_device_account(transaction, browser.account_id)
        .await?
        .ok_or(CallerError::FreshSignInRequired { challenge: None })?;
    let link = lock_account_link(transaction, browser.account_id, &caller.tenant_id).await?;
    if !browser
        .is_fresh_for_cli_code(state, Some(transaction))
        .await?
    {
        return Err(CallerError::FreshSignInRequired { challenge: None }.into());
    }
    Ok(link)
}

async fn lock_device_account(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<Option<account::Model>, DbErr> {
    // Session ending takes FOR NO KEY UPDATE on the account.
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(account_id)
        .await
}

fn device_poll(row: &Model, now: i64) -> Result<Option<DeviceError>, DeviceError> {
    if row.status == DeviceStatus::Used.as_str() {
        return Err(DeviceError::InvalidGrant);
    }
    if wire_time(row.expires_at) <= now {
        return Err(DeviceError::ExpiredToken);
    }
    let status = DeviceStatus::try_from(row.status.as_str())?;
    if matches!(status, DeviceStatus::Declined) {
        return Err(DeviceError::AccessDenied);
    }
    if row
        .last_polled_at
        .is_some_and(|last| now - wire_time(last) < row.poll_interval_seconds * MILLIS_PER_SECOND)
    {
        return Ok(Some(DeviceError::SlowDown));
    }
    Ok(matches!(status, DeviceStatus::Pending).then_some(DeviceError::AuthorizationPending))
}

async fn authorize_device_repeat(
    state: &AuthState,
    caller: &Caller,
    account_id: Uuid,
    decision: DeviceDecision,
) -> Result<(), DeviceError> {
    let read = begin_read(state.database.connection()).await?;
    refuse_inactive_account(&read, account_id).await?;
    AccountRepository::builder()
        .connection(&read)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(DeviceError::Unauthorized)?;
    lorebay_core::require_live_tenant(&read, &caller.tenant_id).await?;
    if matches!(decision, DeviceDecision::Approve) {
        linked_person(&read, account_id, &caller.tenant_id)
            .await?
            .filter(|person| person.id == caller.person_id)
            .ok_or(DeviceError::Unauthorized)?;
    }
    read.commit().await?;
    lorebay_core::authorize_repeat(
        &state.library,
        caller,
        WriteOperation::CreateCliSignIn,
        CallTarget::None,
    )
    .await
    .map_err(|error| match error {
        lorebay_core::SpaceError::Caller(error) => DeviceError::Tenant(TenantError::Caller(error)),
        lorebay_core::SpaceError::Tenant(error) => DeviceError::Tenant(error),
        error => DeviceError::Internal(error.into()),
    })?;
    Ok(())
}

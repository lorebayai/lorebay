use std::net::IpAddr;

use chrono::{DateTime, Utc};
use lorebay_messages::{Locale, message};
use lorebay_types::Secret;
use sea_orm::Set;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::access::lock_account_link;
use super::device_sign_in::{
    CLI_DEVICE_NAME, DeviceDecision, DeviceError, DeviceStatus, DeviceStep, DeviceVerification,
    check_device_code_limit, is_approved_or_used, mint_device_codes,
};
use super::person_sign_in::cli_sign_in_is_live;
use super::primary_key;
use crate::caller::SignedInAccount;
use crate::domain::stored::stored_id;
use crate::entity::device_sign_in_request::{ActiveModel, Model};
use crate::entity::person_sign_in;
use crate::fresh_sign_in::{FreshCaller, FreshChallenge, Freshness};
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::{AuthState, PersonAccount, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StartedStep {
    pub id: Uuid,
    pub user_code: Secret<String>,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepState {
    Confirmed,
    Declined,
    Lapsed,
    Waiting,
}

pub(crate) async fn start_step(
    state: &AuthState,
    caller: &PersonAccount,
    address: IpAddr,
    text: Secret<String>,
) -> Result<StartedStep, DeviceError> {
    let challenge = owned_challenge(state, caller, text.expose())?;
    if challenge.until() <= DateTime::<Utc>::from(state.clock.now()).timestamp() {
        return Err(DeviceError::InvalidUserCode);
    }
    let tenant = caller
        .cli_tenant_id
        .as_deref()
        .ok_or(DeviceError::InvalidUserCode)?;
    let tenant_id = stored_id(tenant).ok_or(DeviceError::InvalidUserCode)?;
    check_device_code_limit(state, address).await?;
    let transaction = state.database.begin_write().await?;
    lock_account_link(&transaction, caller.account_id, tenant).await?;
    let sign_in = FreshCaller::from(caller)
        .cli_sign_in(&transaction, true)
        .await?
        .filter(|row| row.tenant_id == tenant_id)
        .ok_or(DeviceError::InvalidUserCode)?;
    let now = DateTime::<Utc>::from(state.clock.now());
    if !cli_sign_in_is_live(&sign_in, now.timestamp_millis(), state.settings.cli_idle) {
        return Err(DeviceError::InvalidUserCode);
    }
    let device = &state.settings.device;
    let expires_in = u64::try_from(challenge.until() - now.timestamp())
        .unwrap_or_default()
        .min(device.code.as_secs());
    if expires_in == 0 {
        return Err(DeviceError::InvalidUserCode);
    }
    let expires_at = DateTime::from_timestamp(now.timestamp() + expires_in as i64, 0)
        .ok_or_else(|| anyhow::anyhow!("invalid CLI step expiry"))?;
    let interval = device.poll.as_secs().min((expires_in / 2).max(1));
    let id = primary_key();
    let codes = mint_device_codes(
        &transaction,
        ActiveModel {
            id: Set(id),
            device_name: Set(sign_in.device_name),
            account_id: Set(Some(caller.account_id)),
            tenant_id: Set(Some(sign_in.tenant_id)),
            created_at: Set(now.into()),
            expires_at: Set(expires_at.into()),
            poll_interval_seconds: Set(interval as i64),
            fresh_challenge: Set(Some(text.expose().clone())),
            ..Default::default()
        },
        state.settings.device_code_tries,
    )
    .await?;
    state.database.commit_write(transaction).await?;
    Ok(StartedStep::builder()
        .id(id)
        .user_code(codes.user_code)
        .expires_in(expires_in)
        .interval(interval)
        .build())
}

pub(crate) async fn poll_step(
    state: &AuthState,
    caller: &PersonAccount,
    id: Uuid,
) -> Result<StepState, DeviceError> {
    let transaction = state.database.begin_write().await?;
    let sign_in = FreshCaller::from(caller)
        .cli_sign_in(&transaction, true)
        .await?
        .ok_or(DeviceError::InvalidUserCode)?;
    let requests = DeviceSignInRequestRepository::builder()
        .connection(&transaction)
        .build();
    let row = requests
        .lock_by_id(id)
        .await?
        .ok_or(DeviceError::InvalidUserCode)?;
    let text = row
        .fresh_challenge
        .as_deref()
        .ok_or(DeviceError::InvalidUserCode)?;
    owned_challenge(state, caller, text)?;
    let now = DateTime::<Utc>::from(state.clock.now());
    if !cli_sign_in_is_live(&sign_in, now.timestamp_millis(), state.settings.cli_idle) {
        return Err(DeviceError::InvalidUserCode);
    }
    let step = if row.expires_at <= now {
        StepState::Lapsed
    } else {
        match DeviceStatus::try_from(row.status.as_str())? {
            DeviceStatus::Pending => StepState::Waiting,
            DeviceStatus::Declined => StepState::Declined,
            DeviceStatus::Used => StepState::Confirmed,
            DeviceStatus::Approved => {
                let mut sign_in: person_sign_in::ActiveModel = sign_in.into();
                sign_in.fresh_challenge = Set(row.fresh_challenge.clone());
                PersonSignInRepository::builder()
                    .connection(&transaction)
                    .build()
                    .update(sign_in)
                    .await?;
                let mut row: ActiveModel = row.into();
                row.status = Set(DeviceStatus::Used.as_str().to_owned());
                requests.update(row).await?;
                StepState::Confirmed
            }
        }
    };
    state.database.commit_write(transaction).await?;
    Ok(step)
}

/// The question, action button label, confirmed title, and optional target for a step, worded in `locale`.
pub(super) fn step_question(
    state: &AuthState,
    row: &Model,
    account: Uuid,
    locale: Locale,
) -> Result<DeviceStep, DeviceError> {
    let challenge = step_challenge(state, row, account)?;
    let catalogs = &state.library.settings().catalogs;
    // The stored name is matched on, so only the step messages word it.
    let device = if row.device_name == CLI_DEVICE_NAME {
        message!(messages, "step-unnamed-computer").render(&locale)
    } else {
        Some(row.device_name.clone())
    };
    let step = device.and_then(|device| {
        let step = challenge.step_messages(catalogs, &device)?;
        Some(
            DeviceStep::builder()
                .question(step.question.render(&locale)?)
                .action(step.action.render(&locale)?)
                .confirmed(step.confirmed.render(&locale)?)
                .target(challenge.target().map(str::to_owned))
                .build(),
        )
    });
    Ok(step.ok_or_else(|| anyhow::anyhow!("the CLI step's messages have no words"))?)
}

fn step_challenge(
    state: &AuthState,
    row: &Model,
    account: Uuid,
) -> Result<FreshChallenge, DeviceError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    if row.account_id != Some(account) || row.expires_at <= now {
        return Err(DeviceError::InvalidUserCode);
    }
    row.fresh_challenge
        .as_deref()
        .and_then(|text| FreshChallenge::open(text, &state.identity.hash_key))
        .ok_or(DeviceError::InvalidUserCode)
}

pub(super) async fn decide_step(
    state: &AuthState,
    caller: &SignedInAccount,
    input: &DeviceVerification,
    decision: DeviceDecision,
    row: Model,
) -> Result<(), DeviceError> {
    step_challenge(state, &row, caller.account_id)?;
    if input.namespace_supplied {
        return Err(DeviceError::NamespaceUnexpected);
    }
    let challenge = row
        .fresh_challenge
        .as_deref()
        .ok_or(DeviceError::InvalidUserCode)?;
    let transaction = state.database.begin_write().await?;
    let proof = FreshCaller::from(caller)
        .cli_step_freshness(state, &transaction, challenge)
        .await?;
    let requests = DeviceSignInRequestRepository::builder()
        .connection(&transaction)
        .build();
    let row = requests
        .lock_by_id(row.id)
        .await?
        .ok_or(DeviceError::InvalidUserCode)?;
    if row.account_id == Some(caller.account_id) && is_approved_or_used(&row.status) {
        return Err(DeviceError::AlreadyUsed);
    }
    if row.status != DeviceStatus::Pending.as_str() {
        return Err(DeviceError::InvalidUserCode);
    }
    step_challenge(state, &row, caller.account_id)?;
    if let Freshness::Stale(error) = proof {
        return Err(DeviceError::Caller(error));
    }
    let status = match decision {
        DeviceDecision::Approve => DeviceStatus::Approved,
        DeviceDecision::Decline => DeviceStatus::Declined,
    };
    let mut row: ActiveModel = row.into();
    row.status = Set(status.as_str().to_owned());
    requests.update(row).await?;
    state.database.commit_write(transaction).await?;
    Ok(())
}

fn owned_challenge(
    state: &AuthState,
    caller: &PersonAccount,
    text: &str,
) -> Result<FreshChallenge, DeviceError> {
    FreshChallenge::open(text, &state.identity.hash_key)
        .filter(|challenge| challenge.names_cli(caller.account_id, caller.session_id))
        .ok_or(DeviceError::InvalidUserCode)
}

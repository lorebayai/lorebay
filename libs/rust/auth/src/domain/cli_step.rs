use chrono::{DateTime, Utc};
use lorebay_core::{FreshAction, FreshAsk, FreshNeed};
use lorebay_http::RouteCall;
use lorebay_types::Secret;
use sea_orm::{DatabaseTransaction, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::device_sign_in::{
    DeviceDecision, DeviceError, DeviceStatus, DeviceVerification, mint_device_codes,
};
use super::person_sign_in::cli_sign_in_is_live;
use super::primary_key;
use crate::entity::device_sign_in_request::{ActiveModel, Model};
use crate::entity::person_sign_in;
use crate::fresh_sign_in::{FreshCaller, FreshChallenge, Freshness, freshness};
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::{AuthState, PersonAccount};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StartedStep {
    pub id: Uuid,
    pub user_code: Secret<String>,
    pub expires_in: u64,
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
    text: Secret<String>,
) -> Result<StartedStep, DeviceError> {
    let challenge = owned_challenge(state, caller, text.expose())?;
    let transaction = state.database.begin_write().await?;
    let sign_in = FreshCaller::from(caller)
        .cli_sign_in(&transaction, true)
        .await?
        .ok_or(DeviceError::InvalidUserCode)?;
    let now = DateTime::<Utc>::from(state.clock.now());
    if !cli_sign_in_is_live(&sign_in, now.timestamp_millis()) {
        return Err(DeviceError::InvalidUserCode);
    }
    let expires_in = u64::try_from(challenge.until() - now.timestamp())
        .unwrap_or_default()
        .min(state.config.device_request_lifetime_seconds);
    if expires_in == 0 {
        return Err(DeviceError::InvalidUserCode);
    }
    let expires_at = DateTime::from_timestamp(now.timestamp() + expires_in as i64, 0)
        .ok_or_else(|| anyhow::anyhow!("invalid CLI step expiry"))?;
    let id = primary_key();
    let codes = mint_device_codes(
        &transaction,
        ActiveModel {
            id: Set(id),
            account_id: Set(Some(caller.account_id)),
            tenant_id: Set(Some(sign_in.tenant_id)),
            created_at: Set(now.into()),
            expires_at: Set(expires_at.into()),
            poll_interval_seconds: Set(state.config.device_poll_interval_seconds as i64),
            fresh_challenge: Set(Some(text.expose().clone())),
            ..Default::default()
        },
    )
    .await?;
    state.database.commit_write(transaction).await?;
    Ok(StartedStep::builder()
        .id(id)
        .user_code(codes.user_code)
        .expires_in(expires_in)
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
    if !cli_sign_in_is_live(&sign_in, now.timestamp_millis()) {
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

pub(super) fn step_label(
    state: &AuthState,
    row: &Model,
    account: Uuid,
) -> Result<String, DeviceError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    if row.account_id != Some(account) || row.expires_at <= now {
        return Err(DeviceError::InvalidUserCode);
    }
    row.fresh_challenge
        .as_deref()
        .and_then(|text| FreshChallenge::open(text, &state.identity.hash_key))
        .map(|challenge| challenge.label().to_owned())
        .ok_or(DeviceError::InvalidUserCode)
}

pub(super) async fn decide_step(
    state: &AuthState,
    caller: &PersonAccount,
    input: &DeviceVerification,
    decision: DeviceDecision,
    row: Model,
) -> Result<(), DeviceError> {
    step_label(state, &row, caller.account_id)?;
    if input.namespace.is_some() {
        return Err(DeviceError::NamespaceUnexpected);
    }
    let transaction = state.database.begin_write().await?;
    let browser = FreshCaller::from(caller);
    let proof = step_freshness(state, &transaction, &browser, row.id).await?;
    let requests = DeviceSignInRequestRepository::builder()
        .connection(&transaction)
        .build();
    let row = requests
        .lock_by_id(row.id)
        .await?
        .filter(|row| row.status == DeviceStatus::Pending.as_str())
        .ok_or(DeviceError::InvalidUserCode)?;
    step_label(state, &row, caller.account_id)?;
    if let Freshness::Stale(challenge) = proof {
        return Err(DeviceError::FreshSignInRequired(challenge));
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

async fn step_freshness(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    browser: &FreshCaller,
    id: Uuid,
) -> anyhow::Result<Freshness> {
    // The form is submitted again after sign-in, so freshness follows the step ID.
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/me/device-requests/{user_code}")
        .object_ids([id])
        .build();
    let ask = FreshAsk {
        need: FreshNeed::Read(&call, ""),
        action: FreshAction {
            operation: "create_cli_sign_in_decide",
            label: "confirming a CLI command",
            target: "",
        },
    };
    freshness(state.fresh_parts(), transaction, browser, ask, true).await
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

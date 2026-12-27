use crate::repository::personal_token::PersonalTokenRepository;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use lorebay_core::{AccountCall, ActorChannel, WriteOperation};
use lorebay_http::{Claim, KeyedWrite, RecordedOutcome, claim_write};
use sea_orm::DatabaseTransaction;
use serde_json::{Map, Value, json};
use tokio::time::sleep;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::account_deletion::refuse_inactive_account;
use super::session::{SessionError, session_idle_cutoff};
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::inbound::sessions::SessionEndInput;
use crate::inbound::{
    AccountEvent, AccountEventKind, AccountInbound, SessionsEnd, append_account_event,
};
use crate::repository::account::AccountRepository;
use crate::repository::device::DeviceRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::SessionRepository;

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EndSessionInput {
    pub account_id: Uuid,
    pub current: Uuid,
    /// None ends all other browser sessions and CLI sign-ins.
    pub target: Option<Uuid>,
}

/// Waits for the first whole second from `ended_at` on; not at all without an outside issuer.
pub(crate) async fn wait_for_next_second(state: &AuthState, ended_at: SystemTime) {
    if state.identity.outside_tokens.issuers().next().is_none() {
        return;
    }
    let Ok(ended) = ended_at.duration_since(UNIX_EPOCH) else {
        return;
    };
    let seconds = ended.as_secs() + u64::from(ended.subsec_nanos() > 0);
    let until = UNIX_EPOCH + Duration::from_secs(seconds);
    let too_long = until.duration_since(ended_at).unwrap_or_default() + ISSUER_TIME_STEP;
    // Read again after each sleep; a clock a whole step or more before `ended_at` ends the wait.
    while let Ok(left) = until.duration_since(state.clock.now())
        && !left.is_zero()
        && left < too_long
    {
        sleep(left).await;
    }
}

pub(crate) async fn end_sessions_keyed(
    state: &AuthState,
    input: EndSessionInput,
    keyed: Option<&KeyedWrite>,
) -> Result<(u64, u64, u64, bool), SessionError> {
    let transaction = state.database.begin_write().await?;
    let result = async {
        let claim = match keyed {
            Some(keyed) => Some(claim_write(&transaction, keyed).await?),
            None => None,
        };
        if let Some(Claim::Recorded(outcome)) = claim {
            let sessions = SessionRepository::builder()
                .connection(&transaction)
                .build()
                .count_existing_in(&outcome.result_ids)
                .await?;
            let cli = PersonSignInRepository::builder()
                .connection(&transaction)
                .build()
                .count_existing_in(&outcome.result_ids)
                .await?;
            let tokens = PersonalTokenRepository::builder()
                .connection(&transaction)
                .build()
                .count_ids(&outcome.result_ids)
                .await?;
            return Ok(PreparedWrite::empty((sessions, cli, tokens, false)));
        }
        let (mut prepared, ids) = prepare_end(state, &transaction, input).await?;
        if let Some(Claim::Fresh(run)) = claim {
            run.record(
                &transaction,
                &RecordedOutcome {
                    status: 200,
                    result_ids: ids,
                    erasure_entry_id: None,
                },
            )
            .await?;
        }
        let (kind, id) = input
            .target
            .map_or(("account", input.account_id), |id| ("session", id));
        prepared.records.push(account_scoped_record(
            WriteOperation::DeleteSession,
            input.account_id,
            kind,
            id,
        ));
        let (browsers, cli_sign_ins, tokens) = prepared.value;
        Ok::<_, SessionError>(prepared.with_value((browsers, cli_sign_ins, tokens, true)))
    }
    .await;
    finish_write(&state.library, transaction, result, "end sessions").await
}

async fn prepare_end(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: EndSessionInput,
) -> Result<(PreparedWrite<(u64, u64, u64)>, Vec<Uuid>), SessionError> {
    let operation = WriteOperation::DeleteSession;
    let call = AccountCall {
        account_id: input.account_id,
        operation: operation.into(),
        channel: ActorChannel::Web,
    };
    if let Some(target) = input.target {
        state
            .library
            .allow_account_call(transaction, &call)
            .await??;
        AccountRepository::builder()
            .connection(transaction)
            .build()
            .lock_for_no_key_update(input.account_id)
            .await?
            .ok_or(SessionError::NotFound)?;
        refuse_inactive_account(transaction, input.account_id).await?;
        state
            .library
            .allow_account_write(transaction, input.account_id, operation)
            .await??;
        end_single(state, transaction, input, target).await?;
        return Ok((PreparedWrite::empty((1, 0, 0)), vec![target]));
    }
    let prepared = AccountInbound::new(state.clone())
        .prepare_session_end(
            transaction,
            SessionEndInput {
                account_id: input.account_id,
                except: Some(input.current),
                reason: SessionsEnd::SignedOutElsewhere,
                call: Some(call),
                cutoff: None,
            },
        )
        .await?;
    let detail = &prepared.value;
    let counts = (
        detail.live_sessions.len() as u64,
        detail.cli_sign_in_ids.len() as u64,
        detail.token_ids.len() as u64,
    );
    let ids = detail
        .live_sessions
        .iter()
        .chain(&detail.cli_sign_in_ids)
        .chain(&detail.token_ids)
        .copied()
        .collect();
    Ok((prepared.with_value(counts), ids))
}

async fn end_single(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    input: EndSessionInput,
    target: Uuid,
) -> Result<(), SessionError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let ended = SessionRepository::builder()
        .connection(transaction)
        .build()
        .end_for_account(
            input.account_id,
            target,
            now.fixed_offset(),
            session_idle_cutoff(now.timestamp_millis(), state.settings.browser_idle)?,
        )
        .await?;
    if ended == 0 {
        return Err(SessionError::NotFound);
    }
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_sessions(&[target])
        .await?;
    let metadata = sign_out_metadata(transaction, input.account_id, input.current, false).await?;
    append_account_event(
        &state.library,
        transaction,
        AccountEvent::builder()
            .account_id(input.account_id)
            .operation("DeleteSession")
            .kind(AccountEventKind::SignedOut)
            .metadata(metadata)
            .occurred_at(now)
            .build(),
    )
    .await?;
    Ok(())
}

pub(crate) async fn sign_out_metadata(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    session_id: Uuid,
    cli: bool,
) -> Result<Map<String, Value>, SessionError> {
    let session = SessionRepository::builder()
        .connection(transaction)
        .build()
        .by_id(session_id)
        .await?
        .ok_or(SessionError::NotFound)?;
    let device = DeviceRepository::builder()
        .connection(transaction)
        .build()
        .by_account_and_hash(account_id, &session.device_hash)
        .await?;
    let mut metadata = Map::new();
    metadata.insert(
        "browser".into(),
        json!(device.as_ref().and_then(|device| device.browser.as_ref())),
    );
    metadata.insert(
        "system".into(),
        json!(device.as_ref().and_then(|device| device.system.as_ref())),
    );
    metadata.insert(
        "ended".into(),
        if cli {
            json!(["browsers", "cli_sign_ins"])
        } else {
            json!(["browsers"])
        },
    );
    Ok(metadata)
}

// Outside tokens time a sign-in in whole seconds, so one just after an ending can read as older.
const ISSUER_TIME_STEP: Duration = Duration::from_secs(1);

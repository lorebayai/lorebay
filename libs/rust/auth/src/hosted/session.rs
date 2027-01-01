use std::time::Duration;

use chrono::{DateTime, Datelike, TimeDelta, Utc};
use lorebay_core::WriteOperation;
use lorebay_http::ApiTime;
use lorebay_messages::{Message, message};
use lorebay_storage::restore_released_at;
use lorebay_types::{Secret, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set, TransactionTrait};
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::{refuse_deleted_identity, refuse_inactive_account};
use crate::domain::operator::{
    has_unmarked_waiting_act_in, mark_waiting_acts_used_in, record_act_use,
};
use crate::domain::primary_key;
use crate::domain::recovery_proof::{RECOVERY_WINDOW, RecoveryProof, mint};
use crate::domain::session::{
    DeviceSignIn, SessionError, SignInLanguages, adopt_languages, parse_client_agent,
    record_device, session_is_live,
};
use crate::domain::stored::stored_time;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, session};
use crate::fresh_sign_in::{AuthTimeProof, FreshProof, bind_challenge};
use crate::inbound::{
    AccountEvent, AccountEventKind, AccountInbound, InboundError, OutsideAccount,
    append_account_event,
};
use crate::oidc_verifier::OutsideToken;
use crate::repository::account::AccountRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::session::SessionRepository;
use crate::{AuthState, Settings, messages};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceHeaders<'a> {
    pub(crate) device_id: &'a str,
    pub(crate) client_agent: Option<&'a str>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HostedSession {
    pub(crate) created: bool,
    pub(crate) session_id: Uuid,
    pub(crate) method: String,
    pub(crate) new_device: bool,
    pub(crate) signed_in_at: ApiTime,
    /// Only on the call that recorded a recovery session.
    #[builder(default = None)]
    pub(crate) recovery: Option<RecoveryProof>,
}

/// What a hosted start's request carries beside its token and device.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct HostedSessionInput<'a> {
    pub(crate) fresh_challenge: Option<Secret<&'a str>>,
    #[builder(default = None)]
    pub(crate) request_link: Option<&'a str>,
    pub(crate) provider: Option<&'a str>,
    pub(crate) recovery_expires_at: Option<DateTime<Utc>>,
    #[builder(default = SignInLanguages::default())]
    pub(crate) languages: SignInLanguages,
}

#[derive(Debug, Error)]
pub(crate) enum HostedSessionError {
    #[error(transparent)]
    Inbound(#[from] InboundError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    RecoveryExpiry,
    #[error("This session ended.")]
    SessionEnded,
    #[error("Sign-in required.")]
    Unauthorized,
}

impl HostedSessionError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::Inbound(error) => error.message(),
            Self::RecoveryExpiry => message!(messages, "auth-validation-failed-recovery-expiry"),
            Self::Internal(_) | Self::SessionEnded | Self::Unauthorized => Message::default(),
        }
    }
}

impl From<DbErr> for HostedSessionError {
    fn from(error: DbErr) -> Self {
        Self::Internal(error.into())
    }
}

pub(crate) async fn start_hosted_session(
    state: &AuthState,
    bearer: &Secret<String>,
    device: &DeviceHeaders<'_>,
    input: HostedSessionInput<'_>,
) -> Result<HostedSession, HostedSessionError> {
    let token = state
        .identity
        .outside_tokens
        .verify(bearer, state.clock.as_ref())
        .await?
        .ok_or(HostedSessionError::Unauthorized)?;
    let now = DateTime::<Utc>::from(state.clock.now());
    refuse_before_release(state, token.signed_in_at).await?;
    let (Some(session_key), Some(method)) = (&token.session_key, &token.method) else {
        return Err(HostedSessionError::SessionEnded);
    };
    if let Some(recorded) = find_recorded_session(
        state,
        &token.issuer,
        &token.subject,
        session_key,
        now.timestamp_millis(),
    )
    .await?
    {
        return Ok(recorded);
    }
    let session_key = session_key.clone();
    let method = method.clone();
    finish_first_use(state, token, (session_key, method, now), (device, input)).await
}

// Refuse pre-release outside sign-ins before looking up or creating any account.
async fn refuse_before_release(
    state: &AuthState,
    signed_in_at: Option<DateTime<Utc>>,
) -> Result<(), HostedSessionError> {
    if let Some(released_at) = restore_released_at(state.database.connection()).await?
        && signed_in_at.is_none_or(|at| at <= released_at.to_utc())
    {
        return Err(HostedSessionError::SessionEnded);
    }
    Ok(())
}

async fn finish_first_use(
    state: &AuthState,
    token: OutsideToken,
    (session_key, method, now): (String, String, DateTime<Utc>),
    (device, input): (&DeviceHeaders<'_>, HostedSessionInput<'_>),
) -> Result<HostedSession, HostedSessionError> {
    let Some(signed_in_at) = first_use_time(&state.settings, token.signed_in_at, now)? else {
        return Err(HostedSessionError::SessionEnded);
    };
    // Only a session this call records can gain a proof.
    let recovery = input
        .recovery_expires_at
        .map(|deadline| recovery_proof(state, &token, deadline, now))
        .transpose()?;
    let method = recovery
        .as_ref()
        .map_or(method, |_| RECOVERY_METHOD.to_owned());
    let outside = OutsideAccount::builder()
        .issuer(token.issuer)
        .subject(token.subject)
        .email(token.email)
        .email_verified(token.email_verified)
        .name(token.name)
        .username(token.preferred_username)
        .build();
    let account_id = AccountInbound::new(state.clone())
        .ensure_account(outside)
        .await?;
    let sign_in = HostedSignIn::builder()
        .session_key(session_key)
        .method(input.provider.map_or(method, str::to_owned))
        .signed_in_at(signed_in_at.fixed_offset())
        .qualifying(token.qualifying)
        .auth_time(token.auth_time)
        .fresh_challenge(input.fresh_challenge.filter(|_| recovery.is_none()))
        .request_link(input.request_link.filter(|_| recovery.is_none()))
        .recovery(recovery)
        .languages(input.languages)
        .now(now)
        .build();
    commit_first_use(state, account_id, &sign_in, device).await
}

const RECOVERY_METHOD: &str = "recovery";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct HostedSignIn<'a> {
    session_key: String,
    method: String,
    signed_in_at: DateTimeWithTimeZone,
    qualifying: Option<(String, DateTime<Utc>)>,
    auth_time: AuthTimeProof,
    fresh_challenge: Option<Secret<&'a str>>,
    request_link: Option<&'a str>,
    recovery: Option<RecoveryProof>,
    languages: SignInLanguages,
    now: DateTime<Utc>,
}

/// A recovery link's token shows no fresh sign-in, and its proof lapses within an hour of it.
fn recovery_proof(
    state: &AuthState,
    token: &OutsideToken,
    deadline: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<RecoveryProof, HostedSessionError> {
    let latest = token
        .signed_in_at
        .filter(|_| token.qualifying.is_none())
        .map(|signed_in_at| (signed_in_at.min(now) + RECOVERY_WINDOW).min(token.expires_at));
    if latest.is_none_or(|latest| deadline <= now || deadline > latest) {
        return Err(HostedSessionError::RecoveryExpiry);
    }
    Ok(mint(&state.identity.hash_key, deadline).map_err(anyhow::Error::from)?)
}

async fn commit_first_use(
    state: &AuthState,
    account_id: Uuid,
    sign_in: &HostedSignIn<'_>,
    device: &DeviceHeaders<'_>,
) -> Result<HostedSession, HostedSessionError> {
    let transaction = state.database.begin_write().await?;
    let result = prepare_hosted_session(state, &transaction, account_id, sign_in, device).await;
    finish_write(
        &state.library,
        transaction,
        result,
        "hosted session creation",
    )
    .await
}

/// The provider's sign-in time, when a first use may still take it.
fn first_use_time(
    settings: &Settings,
    signed_in_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, HostedSessionError> {
    let skew = TimeDelta::from_std(settings.clock.skew).map_err(anyhow::Error::from)?;
    let window = TimeDelta::from_std(settings.first_sign_in).map_err(anyhow::Error::from)?;
    Ok(signed_in_at.filter(|time| {
        (0..=9999).contains(&time.year()) && (-skew..=window).contains(&(now - *time))
    }))
}

async fn find_recorded_session(
    state: &AuthState,
    issuer: &str,
    subject: &str,
    session_key: &str,
    now: i64,
) -> Result<Option<HostedSession>, HostedSessionError> {
    let transaction = state.database.connection().begin().await?;
    let identity = AccountIdentityRepository::builder()
        .connection(&transaction)
        .build()
        .by_pair(issuer, subject)
        .await?;
    let (recorded, needs_close_use) = if let Some(identity) = identity {
        refuse_inactive_account(&transaction, identity.account_id)
            .await
            .map_err(InboundError::from)?;
        let used = (now, state.settings.browser_idle);
        let found = recorded_session(&transaction, identity.account_id, session_key, used).await?;
        let needs_use = if found.is_some() {
            has_unmarked_waiting_act_in(&transaction, identity.account_id).await?
        } else {
            false
        };
        (
            found.map(|session| (identity.account_id, session)),
            needs_use,
        )
    } else {
        refuse_deleted_identity(&transaction, issuer, subject)
            .await
            .map_err(InboundError::from)?;
        (None, false)
    };
    transaction.commit().await?;
    let Some((account_id, session)) = recorded else {
        return Ok(None);
    };
    if needs_close_use {
        record_act_use(
            &state.database,
            account_id,
            state.clock.now(),
            state.org_objectors.as_ref(),
        )
        .await
        .map_err(InboundError::from)?;
    }
    Ok(Some(session))
}

async fn recorded_session(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    session_key: &str,
    (now, idle): (i64, Duration),
) -> Result<Option<HostedSession>, HostedSessionError> {
    let Some(row) = SessionRepository::builder()
        .connection(transaction)
        .build()
        .by_outside_session(account_id, session_key)
        .await?
    else {
        return Ok(None);
    };
    if !session_is_live(&row, now, idle)? {
        return Err(HostedSessionError::SessionEnded);
    }
    Ok(Some(
        HostedSession::builder()
            .created(false)
            .session_id(row.id)
            .method(row.method)
            .new_device(row.new_device)
            .signed_in_at(ApiTime(row.signed_in_at.to_utc()))
            .build(),
    ))
}

async fn prepare_hosted_session(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    sign_in: &HostedSignIn<'_>,
    device: &DeviceHeaders<'_>,
) -> Result<PreparedWrite<HostedSession>, HostedSessionError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts.lock_for_no_key_update(account_id).await?;
    refuse_inactive_account(transaction, account_id)
        .await
        .map_err(InboundError::from)?;
    let account = account.ok_or(HostedSessionError::SessionEnded)?;
    // A concurrent first use can record the session before the account lock is acquired.
    if let Some(recorded) = recorded_session(
        transaction,
        account.id,
        &sign_in.session_key,
        (sign_in.now.timestamp_millis(), state.settings.browser_idle),
    )
    .await?
    {
        mark_waiting_acts_used_in(
            transaction,
            account.id,
            state.clock.now(),
            state.org_objectors.as_ref(),
        )
        .await?;
        return Ok(PreparedWrite::empty(recorded));
    }
    if account
        .signed_out_before
        .is_some_and(|cutoff| cutoff > sign_in.signed_in_at)
    {
        return Err(HostedSessionError::SessionEnded);
    }
    adopt_languages(
        state,
        transaction,
        &account,
        &sign_in.languages,
        sign_in.now.fixed_offset(),
    )
    .await
    .map_err(|error| match error {
        SessionError::Inbound(error) => HostedSessionError::Inbound(error),
        SessionError::Database(error) => HostedSessionError::Internal(error.into()),
        SessionError::Internal(error) => HostedSessionError::Internal(error),
        other => HostedSessionError::Internal(other.into()),
    })?;
    let created = record_first_use(state, transaction, &account, sign_in, device).await?;
    accounts.mark_signed_in(&account).await?;
    Ok(created)
}

async fn record_first_use(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: &account::Model,
    sign_in: &HostedSignIn<'_>,
    headers: &DeviceHeaders<'_>,
) -> Result<PreparedWrite<HostedSession>, HostedSessionError> {
    let account_id = account.id;
    let first_sign_in = !account.signed_in_before;
    let device = DeviceSignIn::builder()
        .account_id(account_id)
        .device_id(headers.device_id)
        .client_agent(headers.client_agent)
        .signed_in_at(sign_in.signed_in_at)
        .build();
    let device = record_device(transaction, &device).await?;
    let id = insert_session(state, transaction, account_id, sign_in, &device).await?;
    let (_, new_device) = device;
    let (browser, system) = parse_client_agent(headers.client_agent);
    let metadata = Map::from_iter([
        (
            "new_browser".into(),
            Value::from(new_device && !first_sign_in),
        ),
        ("first_sign_in".into(), Value::from(first_sign_in)),
        ("browser".into(), Value::from(browser)),
        ("system".into(), Value::from(system)),
    ]);
    let event = AccountEvent::builder()
        .account_id(account_id)
        .operation("CreateSession")
        .kind(AccountEventKind::SignedIn)
        .metadata(metadata)
        .occurred_at(sign_in.now)
        .build();
    append_account_event(&state.library, transaction, event).await?;
    mark_waiting_acts_used_in(
        transaction,
        account_id,
        state.clock.now(),
        state.org_objectors.as_ref(),
    )
    .await?;

    let record = account_scoped_record(WriteOperation::CreateSession, account_id, "session", id);
    let created = HostedSession::builder()
        .created(true)
        .session_id(id)
        .method(sign_in.method.clone())
        .new_device(new_device)
        .signed_in_at(ApiTime(sign_in.signed_in_at.to_utc()))
        .recovery(sign_in.recovery.clone())
        .build();
    Ok(PreparedWrite::records(created, vec![record]))
}

async fn insert_session(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    sign_in: &HostedSignIn<'_>,
    device: &(String, bool),
) -> Result<Uuid, DbErr> {
    let id = primary_key();
    let now = DateTime::<Utc>::from(state.clock.now());
    let fresh_proof = hosted_fresh_proof(state, sign_in, now);
    let fresh_challenge = bind_challenge(
        transaction,
        &state.identity.hash_key,
        account_id,
        sign_in.fresh_challenge.as_ref(),
        fresh_proof,
    )
    .await?;
    let request_link = hosted_request_link(state, sign_in, fresh_proof, now);
    let (qualifying, reusable) = hosted_qualifying(sign_in, fresh_challenge.is_some(), now);
    let last_used_at = stored_time(
        state
            .settings
            .browser_use_at(sign_in.now.timestamp_millis()),
    )?;
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .insert(session::ActiveModel {
            id: Set(id),
            account_id: Set(account_id),
            method: Set(sign_in.method.clone()),
            device_hash: Set(device.0.clone()),
            new_device: Set(device.1),
            signed_in_at: Set(sign_in.signed_in_at),
            last_used_at: Set(last_used_at),
            ended_at: Set(None),
            end_reason: Set(None),
            second_step_passed_at: Set(None),
            outside_session: Set(Some(sign_in.session_key.clone())),
            qualifying_signed_in_at: Set(qualifying.map(|(_, at)| at.fixed_offset())),
            qualifying_method: Set(qualifying.map(|(method, _)| method.clone())),
            proved_at: Set(reusable.map(|(_, at)| at.fixed_offset())),
            proved_method: Set(reusable.map(|(method, _)| method.clone())),
            fresh_challenge_hash: Set(fresh_challenge.as_deref().map(sha256_hex)),
            fresh_challenge: Set(fresh_challenge),
            refresh_token_hash: Set(None),
            recovery_hash: Set(sign_in.recovery.as_ref().map(|proof| proof.hash.clone())),
            recovery_expires_at: Set(sign_in
                .recovery
                .as_ref()
                .map(|proof| proof.expires_at.fixed_offset())),
            recovery_key: Set(None),
            request_link: Set(request_link),
        })
        .await?;
    Ok(id)
}

fn hosted_request_link(
    state: &AuthState,
    sign_in: &HostedSignIn<'_>,
    fresh_proof: FreshProof,
    now: DateTime<Utc>,
) -> Option<String> {
    let cutoff = now
        .timestamp()
        .saturating_sub_unsigned(state.settings.step.as_secs());
    sign_in
        .request_link
        .filter(|_| sign_in.recovery.is_none() && fresh_proof.qualifies_after(cutoff))
        .map(str::to_owned)
}

type QualifyingAt<'a> = (&'a String, DateTime<Utc>);

fn hosted_qualifying<'a>(
    sign_in: &'a HostedSignIn<'_>,
    bound_challenge: bool,
    now: DateTime<Utc>,
) -> (Option<QualifyingAt<'a>>, Option<QualifyingAt<'a>>) {
    let proof = sign_in
        .qualifying
        .as_ref()
        .map(|(method, at)| (method, *at));
    let reusable = proof.filter(|(_, at)| *at <= sign_in.now);
    let qualifying = if bound_challenge {
        proof.map(|(method, at)| (method, at.min(now)))
    } else {
        reusable
    };
    (qualifying, reusable)
}

fn hosted_fresh_proof(
    state: &AuthState,
    sign_in: &HostedSignIn<'_>,
    now: DateTime<Utc>,
) -> FreshProof {
    FreshProof::Hosted {
        now: now.timestamp(),
        qualifying_at: sign_in.qualifying.as_ref().map(|(_, at)| at.timestamp()),
        auth_time: sign_in.auth_time,
        step_skew: state.settings.clock.step_skew,
    }
}

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context, anyhow};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use lorebay_core::{CallerError, WriteOperation};
use lorebay_http::ApiTime;
use lorebay_http::IdempotencyError;
use lorebay_types::{Clock, Secret, sha256_hex, unix_millis};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account::account_scoped_record;
use super::account_deletion::refuse_deleted_account;
use super::account_link;
use super::appearance::{publish_display_change, save_language};
use super::operator::mark_waiting_acts_used_in;
use super::person_sign_in::{
    LoginError, PasswordAge, PasswordAttemptError, check_password_attempt, holds_passwords,
    issue_tokens, new_refresh_token, token_audiences,
};
use super::primary_key;
use super::recovery_proof::{self, RecoveryProof};
use super::sign_up::unconfirmed;
use super::stored::{millis, stored_time};
use super::token::{TokenKind, TokenSubject};
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::{account, session};
use crate::fresh_sign_in::{FreshProof, bind_challenge};
use crate::hosted::DeviceHeaders;
use crate::inbound::{AccountEvent, AccountEventKind, InboundError, append_account_event};
use crate::rate_limit::{RateLimitError, SIGN_IN_PREFIX, reset_rate_limit};
use crate::repository::account::AccountRepository;
use crate::repository::account_password::AccountPasswordRepository;
use crate::repository::device::{DeviceRepository, DeviceUpsert};
use crate::repository::session::SessionRepository;

pub(crate) const RECOVERY_METHOD: &str = "recovery";

const CLIENT_AGENT_MAX_BYTES: usize = 512;
const DEVICE_ID_BYTES: usize = 32;
const DEVICE_ID_CHARS: usize = 43;

/// The browser and system of a `Lorebay-Client-Agent` value, from the fixed list.
pub fn parse_client_agent(agent: Option<&str>) -> (Option<&'static str>, Option<&'static str>) {
    let Some(agent) = agent else {
        return (None, None);
    };
    let bounded = &agent[..agent.floor_char_boundary(CLIENT_AGENT_MAX_BYTES)];
    (parse_browser(bounded), parse_system(bounded))
}

#[derive(Debug, Error)]
pub(crate) enum SessionError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Confirm your email first.")]
    EmailUnconfirmed,
    #[error("Sign-in failed")]
    Failed,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Inbound(#[from] InboundError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Too many tries")]
    Locked {
        retry_after: Duration,
        retry_at: ApiTime,
    },
    #[error("not found")]
    NotFound,
    #[error("This is the only browser signed in.")]
    OnlyBrowser,
}

impl From<AccessError> for SessionError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentEnded { reason, .. } => {
                Self::Internal(anyhow::anyhow!("This tool connection ended: {reason}"))
            }
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Internal(error) => Self::Internal(error),
            other => Self::Internal(other.into()),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceSignIn<'a> {
    pub account_id: Uuid,
    pub device_id: &'a str,
    pub client_agent: Option<&'a str>,
    pub signed_in_at: DateTimeWithTimeZone,
}

/// Optional language choice and browser match sent when a session is opened.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignInLanguages {
    #[builder(default = None)]
    pub language: Option<String>,
    #[builder(default = None)]
    pub detected: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PasswordSessionInput<'a> {
    pub address: IpAddr,
    pub client_agent: Option<&'a str>,
    pub device_id: &'a str,
    pub login: String,
    pub password: Secret<String>,
    pub fresh_challenge: Option<Secret<&'a str>>,
    #[builder(default = None)]
    pub request_link: Option<&'a str>,
    #[builder(default = SignInLanguages::default())]
    pub languages: SignInLanguages,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionStart<'a> {
    #[builder(default = "password")]
    pub method: &'static str,
    #[builder(default = None)]
    pub recovery: Option<RecoveryProof>,
    #[builder(default = None)]
    pub challenge: Option<&'a Secret<&'a str>>,
    #[builder(default = None)]
    pub request_link: Option<&'a str>,
    #[builder(default = SignInLanguages::default())]
    pub languages: SignInLanguages,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionCreated {
    #[builder(default = "password".into())]
    pub method: String,
    #[builder(default = None)]
    pub recovery: Option<RecoveryProof>,
    pub access_token: Secret<String>,
    pub expires_at: ApiTime,
    pub new_device: bool,
    pub refresh_token: Secret<String>,
    pub session_id: Uuid,
    pub signed_in_at: ApiTime,
}

impl From<LoginError> for SessionError {
    fn from(error: LoginError) -> Self {
        match error {
            LoginError::Database(error) => Self::Database(error),
            LoginError::Internal(error) => Self::Internal(error),
            other => Self::Internal(anyhow!(other)),
        }
    }
}

pub(crate) fn session_idle_cutoff(now: i64, idle: Duration) -> Result<DateTimeWithTimeZone, DbErr> {
    stored_time(now - millis(idle))
}

pub(crate) fn session_is_live(
    row: &session::Model,
    now: i64,
    idle: Duration,
) -> Result<bool, DbErr> {
    Ok(row.ended_at.is_none() && row.last_used_at > session_idle_cutoff(now, idle)?)
}

pub(crate) fn valid_device_id(value: &str) -> bool {
    value.len() == DEVICE_ID_CHARS
        && URL_SAFE_NO_PAD
            .decode(value)
            .ok()
            .is_some_and(|bytes| bytes.len() == DEVICE_ID_BYTES)
}

pub(crate) async fn record_device(
    transaction: &DatabaseTransaction,
    device: &DeviceSignIn<'_>,
) -> Result<(String, bool), DbErr> {
    let device_hash = sha256_hex(device.device_id);
    let (browser, system) = parse_client_agent(device.client_agent);
    let new_device = DeviceRepository::builder()
        .connection(transaction)
        .build()
        .upsert(
            DeviceUpsert::builder()
                .account_id(device.account_id)
                .device_hash(device_hash.clone())
                .browser(browser)
                .system(system)
                .signed_in_at(device.signed_in_at)
                .build(),
        )
        .await?;
    Ok((device_hash, new_device))
}

pub(crate) async fn create_password_session(
    state: &AuthState,
    input: PasswordSessionInput<'_>,
) -> Result<SessionCreated, SessionError> {
    let (address_key, account_id, checked) =
        check_password_attempt(state, input.address, &input.login, &input.password)
            .await
            .map_err(|error| map_attempt_error(state, error))?;

    let transaction = state.database.begin_write().await?;
    let device = DeviceHeaders::builder()
        .device_id(input.device_id)
        .client_agent(input.client_agent)
        .build();
    let outcome = match require_same_password(state, &transaction, account_id, checked).await {
        Ok(()) => {
            let account = AccountRepository {
                connection: &transaction,
            }
            .by_id(account_id)
            .await?
            .ok_or(SessionError::Failed)?;
            if super::sign_up::unconfirmed(&account) {
                Err(SessionError::EmailUnconfirmed)
            } else {
                let challenge = input.fresh_challenge.as_ref();
                write_session_and_device(
                    state,
                    &transaction,
                    account_id,
                    &device,
                    SessionStart::builder()
                        .challenge(challenge)
                        .request_link(input.request_link)
                        .languages(input.languages)
                        .build(),
                )
                .await
            }
        }
        Err(error) => Err(error),
    }
    .map(|created| {
        let record = account_scoped_record(
            WriteOperation::CreateSession,
            account_id,
            "session",
            created.session_id,
        );
        PreparedWrite::records(created, vec![record])
    });
    let created = finish_write(&state.library, transaction, outcome, "session creation").await?;
    reset_rate_limit(state.identity.rate_limits.as_ref(), &address_key)
        .await
        .map_err(rate_limit_unavailable)?;
    Ok(created)
}

pub(crate) async fn create_recovery_session(
    state: &AuthState,
    code: &Secret<String>,
    device: &DeviceHeaders<'_>,
    languages: SignInLanguages,
) -> Result<SessionCreated, SessionError> {
    let tx = state.database.begin_write().await?;
    let result = recovery_in(state, &tx, code, device, languages).await;
    finish_write(&state.library, tx, result, "recovery session creation").await
}

async fn recovery_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    code: &Secret<String>,
    device: &DeviceHeaders<'_>,
    languages: SignInLanguages,
) -> Result<PreparedWrite<SessionCreated>, SessionError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let link = account_link::take_in(
        tx,
        &state.identity.hash_key,
        code,
        account_link::RECOVERY,
        now,
    )
    .await?
    .ok_or(SessionError::NotFound)?;
    let proof = recovery_proof::mint(&state.identity.hash_key, link.expires_at.to_utc())
        .map_err(anyhow::Error::from)?;
    let start = SessionStart::builder()
        .method(RECOVERY_METHOD)
        .recovery(Some(proof))
        .languages(languages)
        .build();
    let created = write_session_and_device(state, tx, link.account_id, device, start).await?;
    let record = account_scoped_record(
        WriteOperation::CreateSession,
        link.account_id,
        "session",
        created.session_id,
    );
    Ok(PreparedWrite::records(created, vec![record]))
}

/// Clears the failed password sign-ins counted against a client address.
pub(crate) async fn reset_address_limit(
    state: &AuthState,
    address: IpAddr,
) -> Result<(), SessionError> {
    let address_key = state.identity.address_limit_key(SIGN_IN_PREFIX, address);
    reset_rate_limit(state.identity.rate_limits.as_ref(), &address_key)
        .await
        .map_err(rate_limit_unavailable)
}

/// Refuses a sign-in whose password changed since its check: that change's sign-outs missed it.
/// A login can move to another account, so the account ID must match too.
pub(crate) async fn require_same_password(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    checked: Option<PasswordAge>,
) -> Result<(), SessionError> {
    if !holds_passwords(state) {
        return Ok(());
    }
    // The account lock orders this read after any password change.
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update(account_id)
        .await?;
    let set_at = AccountPasswordRepository::builder()
        .connection(transaction)
        .build()
        .set_at(account_id)
        .await?;
    if checked != Some((account_id, set_at)) {
        return Err(SessionError::Failed);
    }
    Ok(())
}

fn map_attempt_error(state: &AuthState, error: PasswordAttemptError) -> SessionError {
    match error {
        PasswordAttemptError::CheckedRateLimit(error) => rate_limit_error(state, error),
        PasswordAttemptError::HitRateLimit(error) => rate_limit_unavailable(error),
        // A hosted store finds or makes the account in its check, so a refusal arrives through its `anyhow` result.
        PasswordAttemptError::Internal(error) => error
            .downcast::<InboundError>()
            .map_or_else(SessionError::Internal, SessionError::Inbound),
        PasswordAttemptError::WrongCredentials => SessionError::Failed,
    }
}

/// Stores the signed-out choice only when the account has none, and records browser detection.
/// Returns true when the account's chosen language changed and its display hint was published.
pub(crate) async fn adopt_languages(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: &account::Model,
    languages: &SignInLanguages,
    now: DateTimeWithTimeZone,
) -> Result<bool, SessionError> {
    let language = languages
        .language
        .as_ref()
        .filter(|_| account.language.is_none());
    let detected = languages
        .detected
        .as_ref()
        .filter(|value| Some(*value) != account.language_detected.as_ref());
    if language.is_none() && detected.is_none() {
        return Ok(false);
    }
    let accounts = AccountRepository::builder().connection(transaction).build();
    let next_language = language.cloned().map(Some);
    save_language(&accounts, account.id, next_language.as_ref(), detected, now)
        .await
        .map_err(anyhow::Error::from)?;
    if language.is_some() {
        publish_display_change(state, transaction, account.id)
            .await
            .map_err(anyhow::Error::from)?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) async fn write_session_and_device(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    headers: &DeviceHeaders<'_>,
    start: SessionStart<'_>,
) -> Result<SessionCreated, SessionError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(SessionError::Failed)?;
    refuse_deleted_account(transaction, account.id).await?;
    if account.stopped_at.is_some() {
        return Err(SessionError::Failed);
    }
    if unconfirmed(&account) {
        return Err(SessionError::EmailUnconfirmed);
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let signed_in_at = stored_time(now)?;
    adopt_languages(state, transaction, &account, &start.languages, signed_in_at).await?;
    let session_id = primary_key();
    let device = DeviceSignIn::builder()
        .account_id(account.id)
        .device_id(headers.device_id)
        .client_agent(headers.client_agent)
        .signed_in_at(signed_in_at)
        .build();
    let (device_hash, new_device) = record_device(transaction, &device).await?;
    let mut created = build_session_created(state, session_id, account.id, new_device, now)?;
    created.method = start.method.into();
    created.recovery = start.recovery;
    let fresh_challenge = bind_challenge(
        transaction,
        &state.identity.hash_key,
        account.id,
        start.challenge,
        FreshProof::Password(signed_in_at.timestamp()),
    )
    .await?;
    insert_password_session(
        transaction,
        account.id,
        device_hash,
        &created,
        (
            fresh_challenge,
            start.request_link,
            state.settings.browser_use_at(now),
        ),
    )
    .await?;

    let event = AccountEvent::builder()
        .account_id(account.id)
        .operation("CreateSession")
        .kind(AccountEventKind::SignedIn)
        .metadata(sign_in_metadata(&account, new_device, headers.client_agent))
        .occurred_at(created.signed_in_at.0)
        .build();
    append_account_event(&state.library, transaction, event).await?;
    let hook = state.org_objectors.as_ref();
    mark_waiting_acts_used_in(transaction, account.id, state.clock.now(), hook).await?;
    accounts.mark_signed_in(&account).await?;
    Ok(created)
}

async fn insert_password_session(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    device_hash: String,
    created: &SessionCreated,
    (fresh_challenge, request_link, used_at): (Option<String>, Option<&str>, i64),
) -> Result<(), DbErr> {
    let signed_in_at = created.signed_in_at.0.fixed_offset();
    let last_used_at = stored_time(used_at)?;
    let qualifying_at = (created.method == "password").then_some(signed_in_at);
    let qualifying_method = qualifying_at.map(|_| created.method.clone());
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .insert(session::ActiveModel {
            id: Set(created.session_id),
            account_id: Set(account_id),
            method: Set(created.method.clone()),
            device_hash: Set(device_hash),
            new_device: Set(created.new_device),
            signed_in_at: Set(signed_in_at),
            last_used_at: Set(last_used_at),
            ended_at: Set(None),
            end_reason: Set(None),
            second_step_passed_at: Set(None),
            outside_session: Set(None),
            qualifying_signed_in_at: Set(qualifying_at),
            qualifying_method: Set(qualifying_method.clone()),
            proved_at: Set(qualifying_at),
            proved_method: Set(qualifying_method),
            fresh_challenge_hash: Set(fresh_challenge.as_deref().map(sha256_hex)),
            fresh_challenge: Set(fresh_challenge),
            refresh_token_hash: Set(Some(sha256_hex(created.refresh_token.expose()))),
            recovery_hash: Set(created.recovery.as_ref().map(|proof| proof.hash.clone())),
            recovery_expires_at: Set(created
                .recovery
                .as_ref()
                .map(|proof| proof.expires_at.fixed_offset())),
            recovery_key: Set(None),
            request_link: Set(request_link.map(str::to_owned)),
        })
        .await?;
    Ok(())
}

fn sign_in_metadata(
    account: &account::Model,
    new_device: bool,
    client_agent: Option<&str>,
) -> Map<String, Value> {
    let first_sign_in = !account.signed_in_before;
    let (browser, system) = parse_client_agent(client_agent);
    Map::from_iter([
        ("first_sign_in".into(), Value::from(first_sign_in)),
        (
            "new_browser".into(),
            Value::from(new_device && !first_sign_in),
        ),
        ("browser".into(), Value::from(browser)),
        ("system".into(), Value::from(system)),
    ])
}

fn build_session_created(
    state: &AuthState,
    session_id: Uuid,
    account_id: Uuid,
    new_device: bool,
    now: i64,
) -> Result<SessionCreated, SessionError> {
    let signed_in_at = ApiTime(stored_time(now)?.to_utc());
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(account_id)
            .sign_in(session_id)
            .kind(TokenKind::BrowserSession)
            .tenant(None)
            .audiences(token_audiences(state, TokenKind::BrowserSession))
            .build(),
        refresh_token,
        now,
    )?;
    let expiry_seconds = i64::try_from((now / 1000).max(0) as u64 + tokens.expires_in)
        .map_err(anyhow::Error::from)?;
    let expires_at = ApiTime(
        DateTime::from_timestamp(expiry_seconds, 0)
            .context("session access expiry out of range")?,
    );
    Ok(SessionCreated::builder()
        .session_id(session_id)
        .signed_in_at(signed_in_at)
        .new_device(new_device)
        .access_token(tokens.access_token)
        .refresh_token(tokens.refresh_token)
        .expires_at(expires_at)
        .build())
}

pub(crate) fn retry_at(clock: &dyn Clock, retry_after: Duration) -> anyhow::Result<ApiTime> {
    let now = unix_millis(clock.now())?;
    let wait_millis = i64::try_from(retry_after.as_millis())?;
    Ok(ApiTime(
        DateTime::from_timestamp_millis(now.saturating_add(wait_millis))
            .context("retry time out of range")?,
    ))
}

pub(super) fn rate_limit_error(state: &AuthState, error: RateLimitError) -> SessionError {
    match error {
        RateLimitError::Exceeded { retry_after } => {
            match retry_at(state.clock.as_ref(), retry_after) {
                Ok(retry_at) => SessionError::Locked {
                    retry_after,
                    retry_at,
                },
                Err(error) => SessionError::Internal(error),
            }
        }
        RateLimitError::Unavailable(error) => {
            SessionError::Internal(error.context("sign-in rate limiter is unavailable"))
        }
    }
}

pub(super) fn rate_limit_unavailable(error: RateLimitError) -> SessionError {
    match error {
        RateLimitError::Unavailable(error) => {
            SessionError::Internal(error.context("sign-in rate limiter is unavailable"))
        }
        RateLimitError::Exceeded { retry_after } => SessionError::Internal(anyhow!(
            "unexpected rate limit exceeded on hit after {retry_after:?}"
        )),
    }
}

fn parse_browser(agent: &str) -> Option<&'static str> {
    const BROWSERS: &[(&[&str], &str)] = &[
        (&["Edg/", "EdgA/", "EdgiOS/", "Edge/"], "edge"),
        (&["OPR/", "Opera/"], "opera"),
        (&["Firefox/", "FxiOS/"], "firefox"),
        (&["Chrome/", "CriOS/"], "chrome"),
        (&["Safari/"], "safari"),
    ];
    BROWSERS
        .iter()
        .find(|(tokens, _)| tokens.iter().any(|token| agent.contains(token)))
        .map(|(_, browser)| *browser)
}

fn parse_system(agent: &str) -> Option<&'static str> {
    const SYSTEMS: &[(&[&str], &str)] = &[
        (&["iPhone", "iPad", "iPod"], "ios"),
        (&["Android"], "android"),
        (&["CrOS"], "chromeos"),
        (&["Windows"], "windows"),
        (&["Macintosh", "Mac OS X"], "macos"),
        (&["Linux"], "linux"),
    ];
    SYSTEMS
        .iter()
        .find(|(tokens, _)| tokens.iter().any(|token| agent.contains(token)))
        .map(|(_, system)| *system)
}

#[cfg(test)]
mod tests {
    use super::parse_client_agent;

    #[test]
    fn client_agent_parser_classifies_browsers_systems_and_unknowns() {
        let cases = [
            (
                Some(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                ),
                (Some("chrome"), Some("macos")),
            ),
            (
                Some(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
                ),
                (Some("edge"), Some("windows")),
            ),
            (
                Some("Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0"),
                (Some("firefox"), Some("linux")),
            ),
            (
                Some(
                    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1",
                ),
                (Some("safari"), Some("ios")),
            ),
            (
                Some(
                    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 OPR/85.0.0.0",
                ),
                (Some("opera"), Some("android")),
            ),
            (
                Some(
                    "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                ),
                (Some("chrome"), Some("chromeos")),
            ),
            (Some("CustomAgent/1.0"), (None, None)),
            (Some(""), (None, None)),
            (None, (None, None)),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_client_agent(input), expected, "{input:?}");
        }
    }
}

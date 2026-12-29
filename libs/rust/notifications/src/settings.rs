use std::error::Error;

use axum::extract::{FromRequest, Request};
use chrono::DateTime;
use jiff::tz::TimeZone;
use lorebay_auth::{
    AuthProblem, LiveAccountStatus, PersonAccount, lock_notification_account_in,
    read_notification_account_in,
};
use lorebay_core::{
    AccountCall, ActorChannel, CallerError, OperationWriteRecord, RecordRef, Refs, WriteOperation,
    WriteScope,
};
use lorebay_database::{begin_read, is_database_timeout};
use lorebay_http::{
    ApiJson, Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite,
    NOT_FOUND_GENERIC, RecordedOutcome, RequestDigest, RouteCall, claim_write, feature_unsupported,
    server_internal, server_timeout, validation_failed,
};
use lorebay_messages::{Message, message};
use lorebay_problem::{ErrorCode, InvalidField, Problem};
use sea_orm::{ActiveEnum, DatabaseTransaction, DbErr};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::digest::set_digest_setting_in;
use crate::entity::digest_setting::Model as DigestSettingModel;
use crate::preferences::write_preference;
use crate::repository::digest_setting::DigestSettingRows;
use crate::unsubscribe::{UnsubscribeAccountStatus, UnsubscribeError, unsubscribe};
use crate::{
    Category, Channel, Choice, DigestFrequency, DigestSetting, EmailClass, EmailRule,
    NotificationClass, NotificationsState, QuietDays, always_sent, messages,
    notification_preferences,
};

/// Effective email notification settings for one account.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NotificationSettingsResponse {
    always_sent: String,
    digest: DigestSettingsResponse,
    waiting_on_you: Choice,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DigestSettingsResponse {
    frequency: DigestFrequency,
    hour: String,
    skip_quiet_days: Choice,
    time_zone: String,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangeNotificationSettingsRequest {
    #[builder(default = None)]
    #[schema(nullable = false)]
    digest: Option<ChangeDigestSettingsRequest>,
    #[builder(default = None)]
    #[schema(nullable = false)]
    waiting_on_you: Option<Choice>,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ChangeDigestSettingsRequest {
    #[builder(default = None)]
    #[schema(nullable = false)]
    frequency: Option<DigestFrequency>,
    #[builder(default = None)]
    #[schema(nullable = false)]
    hour: Option<String>,
    #[builder(default = None)]
    #[schema(nullable = false)]
    skip_quiet_days: Option<Choice>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UnsubscribeTokenRequest {
    unsubscribe_token: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UnsubscribeResponse {
    pub(crate) category: Category,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SettingsChange {
    #[builder(default = None)]
    digest: Option<DigestChange>,
    #[builder(default = None)]
    waiting_on_you: Option<Choice>,
}

#[derive(Clone, Copy, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DigestChange {
    #[builder(default = None)]
    frequency: Option<DigestFrequency>,
    #[builder(default = None)]
    hour: Option<u8>,
    #[builder(default = None)]
    quiet_days: Option<QuietDays>,
}

#[derive(Debug, Error)]
pub(crate) enum SettingsError {
    #[error("{}", self.message().english())]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("{}", self.message().english())]
    InvalidUnsubscribeToken,
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl SettingsError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => CallerError::AccountDeleted.message(),
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Idempotency(error) => error.message(),
            Self::InvalidUnsubscribeToken => {
                message!(messages, "notifications-unsubscribe-token-invalid")
            }
            Self::NotFound | Self::Unavailable(_) => Message::default(),
        }
    }
}

impl SettingsChange {
    fn canonical(&self) -> ChangeNotificationSettingsRequest {
        ChangeNotificationSettingsRequest {
            digest: self.digest.map(|d| ChangeDigestSettingsRequest {
                frequency: d.frequency,
                hour: d.hour.map(|h| format!("{h:02}:00")),
                skip_quiet_days: d.quiet_days.map(skip_choice),
            }),
            waiting_on_you: self.waiting_on_you,
        }
    }
}

impl From<DbErr> for SettingsError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

pub(crate) fn require_email_support(state: &NotificationsState) -> Result<(), AuthProblem> {
    if state
        .notifier
        .capabilities()
        .channels
        .contains(&Channel::Email)
    {
        return Ok(());
    }
    Err(feature_unsupported("email").into())
}

/// Effective email notification settings read inside a caller-supplied snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ExportEmailSettings {
    pub digest_frequency: DigestFrequency,
    pub digest_hour: u8,
    pub digest_skip_quiet_days: bool,
    pub waiting_on_you: Choice,
}

/// Reads notification preferences and effective digest settings in an open transaction.
pub async fn read_export_settings_in(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    default_digest_hour: u8,
) -> Result<ExportEmailSettings, DbErr> {
    let prefs = notification_preferences(tx, account_id).await?;
    let row = DigestSettingRows::new(tx).find(account_id).await?;
    let digest = effective_snapshot(row.as_ref(), prefs.digest, default_digest_hour)?;
    Ok(ExportEmailSettings {
        digest_frequency: digest.frequency,
        digest_hour: digest.hour,
        digest_skip_quiet_days: digest.quiet_days == QuietDays::Skip,
        waiting_on_you: prefs.waiting_on_you,
    })
}

pub(crate) async fn read_settings(
    state: &NotificationsState,
    account_id: Uuid,
) -> Result<NotificationSettingsResponse, SettingsError> {
    let tx = begin_read(state.database.connection()).await?;
    let time_zone = match read_notification_account_in(&tx, account_id).await? {
        LiveAccountStatus::Active { time_zone } => time_zone,
        LiveAccountStatus::Deleting => return Err(SettingsError::AccountDeleted),
        LiveAccountStatus::Stopped => return Err(SettingsError::AccountStopped),
        LiveAccountStatus::Gone => return Err(SettingsError::NotFound),
    };
    let prefs = notification_preferences(&tx, account_id).await?;
    let row = DigestSettingRows::new(&tx).find(account_id).await?;
    tx.commit().await?;
    let digest = effective_snapshot(row.as_ref(), prefs.digest, state.emails.digest_hour)?;
    Ok(build_settings_response(
        state,
        prefs.waiting_on_you,
        digest,
        time_zone,
    ))
}

pub(crate) async fn change_settings_keyed(
    state: &NotificationsState,
    caller: &PersonAccount,
    change: &SettingsChange,
    key: Option<IdempotencyKey>,
) -> Result<NotificationSettingsResponse, SettingsError> {
    let keyed = key
        .map(|k| build_keyed_write(state, caller.account_id, change, k))
        .transpose()?;
    let channel = if caller.cli_tenant_id.is_some() {
        ActorChannel::Cli
    } else {
        ActorChannel::Web
    };
    let call = AccountCall {
        account_id: caller.account_id,
        operation: WriteOperation::ChangeNotificationSettings.into(),
        channel,
    };
    let tx = state.database.begin_write().await?;
    let claim = match keyed.as_ref() {
        Some(k) => Some(claim_write(&tx, k).await),
        None => None,
    };
    if matches!(claim, Some(Ok(Claim::Recorded(_)))) {
        let _ = tx.rollback().await;
        return read_settings(state, caller.account_id).await;
    }
    let result = async {
        let run = claim.transpose()?.and_then(|c| match c {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(_) => None,
        });
        let (response, changed) =
            write_settings_change(state, &tx, caller.account_id, change, &call).await?;
        if let Some(run) = run {
            let outcome = RecordedOutcome {
                status: 200_u16,
                result_ids: vec![caller.account_id],
                erasure_entry_id: None,
            };
            run.record(&tx, &outcome).await?;
        }
        Ok::<_, SettingsError>((response, changed))
    }
    .await;
    match result {
        Ok((response, changed)) => {
            let records = if changed {
                vec![account_settings_record(caller.account_id)]
            } else {
                Vec::new()
            };
            state.library.finish_write(tx, &records, None).await?;
            Ok(response)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

pub(crate) async fn unsubscribe_with_token(
    state: &NotificationsState,
    token: &str,
) -> Result<Category, SettingsError> {
    let keys = state
        .unsubscribe_keys
        .as_ref()
        .ok_or(SettingsError::InvalidUnsubscribeToken)?;
    let categories = supported_categories(state);
    let (_, category) = unsubscribe(
        &state.database,
        keys,
        token,
        &categories,
        async |tx, account_id| {
            Ok(match lock_notification_account_in(tx, account_id).await? {
                LiveAccountStatus::Active { .. } | LiveAccountStatus::Stopped => {
                    UnsubscribeAccountStatus::Active
                }
                LiveAccountStatus::Deleting => UnsubscribeAccountStatus::Deleting,
                LiveAccountStatus::Gone => UnsubscribeAccountStatus::Gone,
            })
        },
    )
    .await
    .map_err(|error| match error {
        UnsubscribeError::Invalid => SettingsError::InvalidUnsubscribeToken,
        UnsubscribeError::Database(cause) => SettingsError::Unavailable(cause.into()),
        UnsubscribeError::Key { .. } => SettingsError::Unavailable(error.into()),
    })?;
    Ok(category)
}

pub(crate) async fn read_json_map(request: Request) -> Result<Map<String, Value>, AuthProblem> {
    ApiJson::<Map<String, Value>>::from_request(request, &())
        .await
        .map(|ApiJson(value)| value)
        .map_err(Into::into)
}

pub(crate) fn parse_signed_change(
    body: &Map<String, Value>,
) -> Result<SettingsChange, AuthProblem> {
    let mut change = SettingsChange::default();
    for (field, value) in body {
        match field.as_str() {
            "always_sent" => {
                return Err(field_problem(
                    field,
                    "read_only",
                    message!(messages, "notifications-validation-failed-always-sent"),
                ));
            }
            "waiting_on_you" => {
                change.waiting_on_you = Some(parse_enum(value, field, on_or_off_message())?);
            }
            "digest" => {
                let obj = value.as_object().ok_or_else(|| {
                    field_problem(
                        "digest",
                        "invalid",
                        message!(messages, "notifications-validation-failed-digest-object"),
                    )
                })?;
                change.digest = Some(parse_digest_change(obj)?);
            }
            _ => {
                return Err(field_problem(field, "unknown", unknown_setting_message()));
            }
        }
    }
    Ok(change)
}

pub(crate) fn parse_unsubscribe_body(body: &Map<String, Value>) -> Result<String, AuthProblem> {
    if let Some(unknown) = body.keys().find(|k| k.as_str() != "unsubscribe_token") {
        return Err(field_problem(unknown, "unknown", unknown_setting_message()));
    }
    match body.get("unsubscribe_token") {
        Some(Value::String(token)) if !token.is_empty() => Ok(UnsubscribeTokenRequest {
            unsubscribe_token: token.clone(),
        }
        .unsubscribe_token),
        Some(Value::String(_)) | None => Err(field_problem(
            "unsubscribe_token",
            "required",
            message!(
                messages,
                "notifications-validation-failed-unsubscribe-token-required"
            ),
        )),
        Some(_) => Err(field_problem(
            "unsubscribe_token",
            "invalid",
            message!(
                messages,
                "notifications-validation-failed-unsubscribe-token-text"
            ),
        )),
    }
}

pub(crate) fn settings_problem(error: SettingsError) -> AuthProblem {
    match error {
        SettingsError::AccountDeleted => CallerError::AccountDeleted.into(),
        SettingsError::AccountStopped => CallerError::AccountStopped.into(),
        SettingsError::Caller(error) => error.into(),
        SettingsError::Idempotency(error) => error.into(),
        SettingsError::InvalidUnsubscribeToken => Problem::builder()
            .code(NOTIFICATIONS_UNSUBSCRIBE_TOKEN_INVALID)
            .detail(error.message())
            .build()
            .into(),
        SettingsError::NotFound => Problem::builder()
            .code(NOT_FOUND_GENERIC)
            .detail(not_found_generic_message())
            .build()
            .into(),
        SettingsError::Unavailable(error) => internal(error.as_ref(), "notification settings"),
    }
}

pub(crate) fn internal(error: &(dyn Error + 'static), operation: &'static str) -> AuthProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}

const NOTIFICATIONS_UNSUBSCRIBE_TOKEN_INVALID: ErrorCode = ErrorCode {
    code: "notifications.unsubscribe_token_invalid",
    status: 422,
    title: "Invalid unsubscribe token",
    exit_code: 2,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DigestSnapshot {
    frequency: DigestFrequency,
    hour: u8,
    quiet_days: QuietDays,
}

fn account_settings_record(account_id: Uuid) -> OperationWriteRecord {
    OperationWriteRecord::builder()
        .operation(WriteOperation::ChangeNotificationSettings)
        .caller(None)
        .scope(WriteScope::Account(account_id.to_string()))
        .space_id(None)
        .refs(vec![
            Refs::builder()
                .record(Some(
                    RecordRef::builder().kind("account").id(account_id).build(),
                ))
                .build(),
        ])
        .build()
}

async fn write_settings_change(
    state: &NotificationsState,
    tx: &DatabaseTransaction,
    account_id: Uuid,
    change: &SettingsChange,
    call: &AccountCall,
) -> Result<(NotificationSettingsResponse, bool), SettingsError> {
    state.library.allow_account_call(tx, call).await??;
    let time_zone = match lock_notification_account_in(tx, account_id).await? {
        LiveAccountStatus::Active { time_zone } => time_zone,
        LiveAccountStatus::Deleting => return Err(SettingsError::AccountDeleted),
        LiveAccountStatus::Stopped => return Err(SettingsError::AccountStopped),
        LiveAccountStatus::Gone => return Err(SettingsError::NotFound),
    };
    state
        .library
        .allow_account_write(tx, account_id, WriteOperation::ChangeNotificationSettings)
        .await??;

    let now = DateTime::from(state.clock.now());
    let prefs = notification_preferences(tx, account_id).await?;
    let current_row = DigestSettingRows::new(tx).lock(account_id).await?;
    let default_hour = state.emails.digest_hour;
    let before = effective_snapshot(current_row.as_ref(), prefs.digest, default_hour)?;
    let mut snapshot = before;
    if let Some(digest) = change.digest {
        snapshot.frequency = digest.frequency.unwrap_or(snapshot.frequency);
        snapshot.hour = digest.hour.unwrap_or(snapshot.hour);
        snapshot.quiet_days = digest.quiet_days.unwrap_or(snapshot.quiet_days);
    }
    let digest_changed = snapshot != before;
    if digest_changed {
        let zone = TimeZone::get(&time_zone)
            .map_err(|_| DbErr::Custom(format!("invalid account time zone: {time_zone}")))?;
        let setting = DigestSetting {
            account_id,
            frequency: snapshot.frequency,
            hour: snapshot.hour,
            quiet_days: snapshot.quiet_days,
            zone,
        };
        set_digest_setting_in(tx, &setting, now, &state.emails).await?;
    }
    let waiting_on_you = change.waiting_on_you.unwrap_or(prefs.waiting_on_you);
    let waiting_changed = waiting_on_you != prefs.waiting_on_you;
    if waiting_changed {
        write_preference(tx, account_id, Category::WaitingOnYou, waiting_on_you, now).await?;
    }
    let response = build_settings_response(state, waiting_on_you, snapshot, time_zone);
    Ok((response, digest_changed || waiting_changed))
}

fn effective_snapshot(
    row: Option<&DigestSettingModel>,
    digest_choice: Choice,
    default_hour: u8,
) -> Result<DigestSnapshot, DbErr> {
    let row_frequency = match row {
        Some(row) => DigestFrequency::try_from_value(&row.frequency)?,
        None => DigestFrequency::Daily,
    };
    let frequency = match digest_choice {
        Choice::Off => DigestFrequency::Off,
        Choice::On => row_frequency,
    };
    let hour = match row {
        Some(row) => u8::try_from(row.hour)
            .ok()
            .filter(|&h| h <= 23)
            .ok_or_else(|| DbErr::Custom("digest hour is outside 0 to 23".into()))?,
        None => default_hour,
    };
    let quiet_days = match row {
        Some(row) if !row.skip_quiet => QuietDays::Send,
        _ => QuietDays::Skip,
    };
    Ok(DigestSnapshot {
        frequency,
        hour,
        quiet_days,
    })
}

fn build_settings_response(
    state: &NotificationsState,
    waiting_on_you: Choice,
    digest: DigestSnapshot,
    time_zone: String,
) -> NotificationSettingsResponse {
    let capabilities = state.notifier.capabilities();
    NotificationSettingsResponse {
        always_sent: always_sent(&state.registry, &capabilities, |surface| {
            state.released.contains(surface)
        }),
        digest: DigestSettingsResponse {
            frequency: digest.frequency,
            hour: format!("{:02}:00", digest.hour),
            skip_quiet_days: skip_choice(digest.quiet_days),
            time_zone,
        },
        waiting_on_you,
    }
}

fn skip_choice(quiet: QuietDays) -> Choice {
    match quiet {
        QuietDays::Skip => Choice::On,
        QuietDays::Send => Choice::Off,
    }
}

fn build_keyed_write(
    state: &NotificationsState,
    account_id: Uuid,
    change: &SettingsChange,
    key: IdempotencyKey,
) -> Result<KeyedWrite, anyhow::Error> {
    let call = RouteCall::builder()
        .method("PATCH")
        .route("/v1/me/notification-settings")
        .object_ids([account_id])
        .build();
    let digest = RequestDigest::of(&call, &change.canonical())?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

fn parse_digest_change(object: &Map<String, Value>) -> Result<DigestChange, AuthProblem> {
    let mut digest = DigestChange::default();
    for (field, value) in object {
        match field.as_str() {
            "frequency" => {
                digest.frequency = Some(parse_enum(
                    value,
                    "digest.frequency",
                    message!(messages, "notifications-validation-failed-digest-frequency"),
                )?)
            }
            "hour" => digest.hour = Some(parse_hour(value)?),
            "skip_quiet_days" => {
                digest.quiet_days = Some(
                    match parse_enum(value, "digest.skip_quiet_days", on_or_off_message())? {
                        Choice::On => QuietDays::Skip,
                        Choice::Off => QuietDays::Send,
                    },
                );
            }
            "time_zone" => {
                return Err(field_problem(
                    "digest.time_zone",
                    "read_only",
                    message!(messages, "notifications-validation-failed-digest-time-zone"),
                ));
            }
            _ => {
                return Err(field_problem(
                    format!("digest.{field}"),
                    "unknown",
                    message!(
                        messages,
                        "notifications-validation-failed-unknown-digest-setting"
                    ),
                ));
            }
        }
    }
    Ok(digest)
}

fn supported_categories(state: &NotificationsState) -> Vec<Category> {
    if !state
        .notifier
        .capabilities()
        .offers_email(EmailClass::Activity)
    {
        return Vec::new();
    }
    let mut categories = vec![Category::Digest];
    for notice in state.registry.types() {
        if matches!(notice.email, EmailRule::ByCategory { .. })
            && let NotificationClass::Activity {
                category: Some(category),
            } = notice.class
            && !categories.contains(&category)
        {
            categories.push(category);
        }
    }
    categories
}

fn parse_enum<T: DeserializeOwned>(
    value: &Value,
    field: &str,
    detail: impl Into<Message>,
) -> Result<T, AuthProblem> {
    value
        .is_string()
        .then(|| serde_json::from_value(value.clone()).ok())
        .flatten()
        .ok_or_else(|| field_problem(field, "invalid", detail))
}

fn parse_hour(value: &Value) -> Result<u8, AuthProblem> {
    let invalid = || {
        field_problem(
            "digest.hour",
            "invalid",
            message!(messages, "notifications-validation-failed-digest-hour"),
        )
    };
    let [a, b, b':', b'0', b'0'] = value.as_str().ok_or_else(invalid)?.as_bytes() else {
        return Err(invalid());
    };
    (a.is_ascii_digit() && b.is_ascii_digit())
        .then(|| (a - b'0') * 10 + (b - b'0'))
        .filter(|&hour| hour <= 23)
        .ok_or_else(invalid)
}

pub(crate) fn not_found_generic_message() -> Message {
    message!(messages, "notifications-not-found-generic")
}

fn on_or_off_message() -> Message {
    message!(messages, "notifications-validation-failed-on-or-off")
}

fn unknown_setting_message() -> Message {
    message!(messages, "notifications-validation-failed-unknown-setting")
}

pub(crate) fn field_problem(
    field: impl Into<String>,
    code: &'static str,
    detail: impl Into<Message>,
) -> AuthProblem {
    validation_failed(vec![
        InvalidField::builder()
            .field(field)
            .code(code)
            .detail(detail)
            .build(),
    ])
    .into()
}

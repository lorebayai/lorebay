use crate::domain::personal_token_lifecycle;
use crate::repository::personal_token::PersonalTokenRepository;
use std::time::{Duration, SystemTime};

use anyhow::Context as _;
use aws_lc_rs::digest::{SHA256, digest};
use chrono::{DateTime, FixedOffset, SubsecRound as _, Utc};
use lorebay_core::{AccountCall, CliSignInEndReason, WriteOperation, WriteOutcome};
use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall, claim_write,
};
use sea_orm::{DatabaseTransaction, Set};
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use uuid::{Builder, Uuid};

use super::events::{AccountEvent, AccountEventKind, append_account_event};
use super::{AccountInbound, InboundError};
use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::{refuse_deleted_account, refuse_inactive_account};
use crate::domain::device_sign_in::delete_approved_device_requests;
use crate::domain::person_sign_in::cli_sign_in_is_live;
use crate::domain::session::{SessionError, session_idle_cutoff};
use crate::domain::session_end::sign_out_metadata;
use crate::domain::tenant_deletion::end_person_sign_ins;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, personal_token};
use crate::repository::account::AccountRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::{EndOthers, SESSION_ID_BATCH_SIZE, SessionRepository};
use crate::token_verifier::PASSKEY_METHOD;

/// The sign-in event that ends an account's sessions.
#[derive(Clone, Debug)]
pub enum SessionsEnd {
    IdentityUnlinked {
        provider: String,
    },
    PasskeyRemoved,
    PasswordChanged,
    PasswordRecovered,
    /// A new authenticator was set up: ends sessions whenever they signed in, whatever the cutoff,
    /// and records no account event. Pass the set-up's own time: the same cutoff replays the first
    /// answer while `history.advanced.write_replay` keeps it.
    SecondStepSetUp,
    /// A setup link reset or set the sign-in: ends every sign-in and records no account event.
    SetupLinkReset,
    SignedOutElsewhere,
}

/// The browser session IDs and credential counts from the write.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EndedSessions {
    /// All browser sessions ended, including idle sessions, in ascending ID order.
    pub sessions: Vec<Uuid>,
    /// Browser sessions that were still live when ended.
    pub browsers: u64,
    pub cli_sign_ins: u64,
    pub tokens: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionEndInput {
    pub account_id: Uuid,
    pub except: Option<Uuid>,
    pub reason: SessionsEnd,
    pub call: Option<AccountCall>,
    pub cutoff: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionEndDetail {
    pub token_ids: Vec<Uuid>,
    pub sessions: Vec<Uuid>,
    pub live_sessions: Vec<Uuid>,
    pub cli_sign_in_ids: Vec<Uuid>,
}

impl SessionEndDetail {
    /// The kinds of credential the change ended, as an account event lists them.
    pub(crate) fn ended_kinds(&self) -> Vec<&'static str> {
        let mut ended = Vec::new();
        if !self.token_ids.is_empty() {
            ended.push("tokens");
        }
        if !self.live_sessions.is_empty() {
            ended.push("browsers");
        }
        if !self.cli_sign_in_ids.is_empty() {
            ended.push("cli_sign_ins");
        }
        ended
    }
}

impl AccountInbound {
    /// Ends matching sessions started strictly before `cutoff`, keeping `except`.
    /// Recovery and sign-out also end approved device requests created through `cutoff`.
    /// Cutoffs use millisecond precision. Identical outcomes replay for `history.advanced.write_replay`.
    pub async fn delete_account_sessions(
        &self,
        account: Uuid,
        except: Option<Uuid>,
        reason: SessionsEnd,
        cutoff: DateTime<Utc>,
    ) -> Result<EndedSessions, InboundError> {
        let transaction = self.state.database.begin_write().await?;
        let result = self
            .prepare_inbound_end(
                &transaction,
                SessionEndInput {
                    account_id: account,
                    except,
                    reason,
                    call: None,
                    cutoff: Some(cutoff),
                },
            )
            .await;
        finish_write(
            &self.state.library,
            transaction,
            result,
            "end account sessions",
        )
        .await
    }

    /// Ends matching sessions in the Host's write with the same cutoff and exception rules.
    /// Identical outcomes replay for `history.advanced.write_replay`. Finish the write with the returned records or roll back on error.
    #[expect(
        clippy::too_many_arguments,
        reason = "the host-write form keeps the inbound call's arguments"
    )]
    pub async fn delete_account_sessions_in_write(
        &self,
        transaction: &DatabaseTransaction,
        account: Uuid,
        except: Option<Uuid>,
        reason: SessionsEnd,
        cutoff: DateTime<Utc>,
    ) -> Result<WriteOutcome<EndedSessions>, InboundError> {
        self.prepare_inbound_end(
            transaction,
            SessionEndInput {
                account_id: account,
                except,
                reason,
                call: None,
                cutoff: Some(cutoff),
            },
        )
        .await
        .map(PreparedWrite::into_outcome)
    }

    pub(crate) async fn prepare_session_end(
        &self,
        transaction: &DatabaseTransaction,
        input: SessionEndInput,
    ) -> Result<PreparedWrite<SessionEndDetail>, SessionError> {
        let account = self
            .lock_session_account(transaction, input.account_id, input.call.as_ref())
            .await?;
        Ok(PreparedWrite::empty(
            self.end_locked(transaction, account, input).await?,
        ))
    }

    async fn prepare_inbound_end(
        &self,
        transaction: &DatabaseTransaction,
        mut input: SessionEndInput,
    ) -> Result<PreparedWrite<EndedSessions>, InboundError> {
        let cutoff = input
            .cutoff
            .context("inbound session end requires a cutoff")?
            .trunc_subsecs(3);
        input.cutoff = Some(cutoff);
        let account_id = input.account_id;
        let account = self
            .lock_session_account(transaction, account_id, None)
            .await?;
        let kept = self.state.library.settings().core.write_replay;
        let write = session_end_write(&input, cutoff, (self.state.clock.now(), kept))?;
        let run = match claim_write(transaction, &write)
            .await
            .map_err(anyhow::Error::from)?
        {
            Claim::Recorded(outcome) => return Ok(PreparedWrite::empty(ended_sessions(&outcome)?)),
            Claim::Fresh(run) => run,
        };
        let detail = self.end_locked(transaction, account, input).await?;
        let outcome = detail.into_recorded();
        let ended = ended_sessions(&outcome)?;
        run.record(transaction, &outcome)
            .await
            .map_err(anyhow::Error::from)?;
        let record = account_scoped_record(
            WriteOperation::DeleteSession,
            account_id,
            "account",
            account_id,
        );
        Ok(PreparedWrite::records(ended, vec![record]))
    }

    async fn end_locked(
        &self,
        transaction: &DatabaseTransaction,
        account: account::Model,
        input: SessionEndInput,
    ) -> Result<SessionEndDetail, SessionError> {
        let account_id = account.id;
        let now = DateTime::<Utc>::from(self.state.clock.now());
        let before = input
            .cutoff
            .filter(|_| !matches!(input.reason, SessionsEnd::SecondStepSetUp))
            .map(|cutoff| cutoff.fixed_offset());
        let ended = end_other_browsers(transaction, &input, before, now).await?;
        let since = session_idle_cutoff(now.timestamp_millis(), self.state.settings.browser_idle)?;
        let live_sessions = ended
            .iter()
            .filter(|(_, last_used)| *last_used > since)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let cli = self
            .lock_cli_sessions(transaction, account_id, (now, before), &input.reason)
            .await?;
        let has_live_cli = cli.as_ref().is_some_and(|(_, _, live)| *live);
        let tokens = self
            .live_personal_tokens(transaction, account_id, (now, before), &input.reason)
            .await?;
        if input.call.is_some() && live_sessions.is_empty() && !has_live_cli && tokens.is_empty() {
            return Err(SessionError::OnlyBrowser);
        }
        let sessions = ended.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let history = RefreshTokenHistoryRepository::builder()
            .connection(transaction)
            .build();
        for batch in sessions.chunks(SESSION_ID_BATCH_SIZE) {
            history.delete_by_sessions(batch).await?;
        }

        let cli = cli.map(|(reason, ids, _)| (reason, ids));
        let cli_sign_in_ids = end_cli_sessions(transaction, account, now, cli, before).await?;

        let token_ids = self
            .end_personal_tokens(transaction, now, &input.reason, tokens)
            .await?;
        let detail = SessionEndDetail {
            token_ids,
            sessions,
            live_sessions,
            cli_sign_in_ids,
        };
        self.record_end_event(
            transaction,
            (account_id, now),
            (input.reason, input.except, input.call.is_some()),
            &detail,
        )
        .await?;
        Ok(detail)
    }

    async fn lock_cli_sessions(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        (now, before): (DateTime<Utc>, Option<DateTime<FixedOffset>>),
        reason: &SessionsEnd,
    ) -> Result<Option<(CliSignInEndReason, Vec<Uuid>, bool)>, SessionError> {
        let Some(cli_reason) = reason.cli_end_reason() else {
            return Ok(None);
        };
        let rows = PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .lock_by_account_for_no_key_update(account_id, before)
            .await?;
        let has_live = rows.iter().any(|row| {
            cli_sign_in_is_live(row, now.timestamp_millis(), self.state.settings.cli_idle)
        });
        let ids = rows.into_iter().map(|row| row.id).collect();
        Ok(Some((cli_reason, ids, has_live)))
    }

    async fn live_personal_tokens(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        (now, before): (DateTime<Utc>, Option<DateTime<FixedOffset>>),
        reason: &SessionsEnd,
    ) -> Result<Vec<personal_token::Model>, SessionError> {
        if reason.cli_end_reason().is_none() {
            return Ok(Vec::new());
        }
        let rows = PersonalTokenRepository::builder()
            .connection(transaction)
            .build()
            .lock_account(account_id)
            .await?;
        Ok(rows
            .into_iter()
            .filter(|row| {
                row.ended_at.is_none()
                    && row.expires_at > now.fixed_offset()
                    && before.is_none_or(|cutoff| row.created_at < cutoff)
            })
            .collect())
    }

    async fn end_personal_tokens(
        &self,
        transaction: &DatabaseTransaction,
        now: DateTime<Utc>,
        reason: &SessionsEnd,
        rows: Vec<personal_token::Model>,
    ) -> Result<Vec<Uuid>, SessionError> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
        if matches!(reason, SessionsEnd::SetupLinkReset) {
            personal_token_lifecycle::stop(
                self.state.library.events(),
                transaction,
                rows,
                ("server_rule", "your sign-in was reset", "server_rule"),
                now.timestamp_millis(),
            )
            .await?;
        } else {
            PersonalTokenRepository::builder()
                .connection(transaction)
                .build()
                .end(&ids, now.fixed_offset(), "revoked", None)
                .await?;
        }
        Ok(ids)
    }

    async fn record_end_event(
        &self,
        transaction: &DatabaseTransaction,
        (account_id, now): (Uuid, DateTime<Utc>),
        (reason, except, called): (SessionsEnd, Option<Uuid>, bool),
        detail: &SessionEndDetail,
    ) -> Result<(), SessionError> {
        if let Some(mut event) = reason.into_event(account_id, now, detail) {
            if let Some(session_id) = except.filter(|_| called) {
                event.metadata =
                    sign_out_metadata(transaction, account_id, session_id, &detail.ended_kinds())
                        .await?;
            }
            append_account_event(&self.state.library, transaction, event).await?;
        }
        Ok(())
    }

    async fn lock_session_account(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        call: Option<&AccountCall>,
    ) -> Result<account::Model, SessionError> {
        if let Some(call) = call {
            self.state
                .library
                .allow_account_call(transaction, call)
                .await??;
        }
        let accounts = AccountRepository::builder().connection(transaction).build();
        let account = accounts
            .lock_for_no_key_update(account_id)
            .await?
            .ok_or(SessionError::NotFound)?;
        if call.is_some() {
            refuse_inactive_account(transaction, account_id).await?;
            self.state
                .library
                .allow_account_write(transaction, account_id, WriteOperation::DeleteSession)
                .await??;
        } else {
            refuse_deleted_account(transaction, account_id).await?;
        }

        Ok(account)
    }
}

impl From<SessionError> for InboundError {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::AccountDeleted => Self::AccountDeleted,
            SessionError::NotFound => Self::NotFound,
            error => Self::Internal(error.into()),
        }
    }
}

impl SessionEndDetail {
    fn into_recorded(self) -> RecordedOutcome {
        let idle = self
            .sessions
            .into_iter()
            .filter(|id| self.live_sessions.binary_search(id).is_err());
        // Nil separates live browser IDs, idle browser IDs and CLI sign-in IDs.
        let ids = self
            .live_sessions
            .iter()
            .copied()
            .chain([Uuid::nil()])
            .chain(idle)
            .chain([Uuid::nil()])
            .chain(self.cli_sign_in_ids)
            .chain([Uuid::nil()])
            .chain(self.token_ids)
            .collect::<Vec<_>>();
        RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(ids)
            .build()
    }
}

impl SessionsEnd {
    const fn cli_end_reason(&self) -> Option<CliSignInEndReason> {
        match self {
            Self::PasswordRecovered => Some(CliSignInEndReason::Recovered),
            Self::SetupLinkReset => Some(CliSignInEndReason::Reset),
            Self::SignedOutElsewhere => Some(CliSignInEndReason::SignedOutElsewhere),
            Self::IdentityUnlinked { .. }
            | Self::PasskeyRemoved
            | Self::PasswordChanged
            | Self::SecondStepSetUp => None,
        }
    }

    fn session_filter(&self) -> (Option<&str>, &'static str) {
        match self {
            Self::IdentityUnlinked { provider } => (Some(provider), "identity_unlinked"),
            Self::PasskeyRemoved => (Some(PASSKEY_METHOD), "passkey_removed"),
            Self::PasswordChanged => (None, "password_changed"),
            Self::PasswordRecovered => (None, "recovered"),
            Self::SecondStepSetUp => (None, "second_step"),
            Self::SetupLinkReset => (None, "reset"),
            Self::SignedOutElsewhere => (None, "signed_out_elsewhere"),
        }
    }

    fn into_event(
        self,
        account_id: Uuid,
        now: DateTime<Utc>,
        detail: &SessionEndDetail,
    ) -> Option<AccountEvent> {
        let mut metadata = Map::new();
        let kind = match self {
            Self::IdentityUnlinked { provider } => {
                metadata.insert("provider".into(), Value::String(provider));
                AccountEventKind::IdentityUnlinked
            }
            Self::PasskeyRemoved => AccountEventKind::PasskeyRemoved,
            Self::PasswordChanged => {
                metadata.insert("via".into(), json!("settings"));
                AccountEventKind::PasswordChanged
            }
            Self::PasswordRecovered => {
                metadata.insert("via".into(), Value::String("recovery".into()));
                AccountEventKind::PasswordChanged
            }
            Self::SecondStepSetUp | Self::SetupLinkReset => return None,
            Self::SignedOutElsewhere => AccountEventKind::SignedOutElsewhere,
        };
        metadata.insert("ended".into(), json!(detail.ended_kinds()));
        Some(
            AccountEvent::builder()
                .account_id(account_id)
                .operation("DeleteSession")
                .kind(kind)
                .metadata(metadata)
                .occurred_at(now)
                .build(),
        )
    }
}

fn session_end_write(
    input: &SessionEndInput,
    cutoff: DateTime<Utc>,
    (received_at, kept): (SystemTime, Duration),
) -> anyhow::Result<KeyedWrite> {
    let account = input.account_id;
    let (method, name) = input.reason.session_filter();
    let parts = serde_json::to_vec(&(
        account,
        name,
        method,
        input.except,
        cutoff.timestamp_micros(),
    ))?;
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest(&SHA256, &parts).as_ref()[..16]);
    // Version 8 is distinct from clients' version 7 idempotency keys.
    let id = Builder::from_custom_bytes(bytes).into_uuid();
    let key = IdempotencyKey::parse_any(&id.to_string(), kept)
        .context("derived session end key is invalid")?;
    let call = RouteCall::builder()
        .method("LIBRARY")
        .route("delete_account_sessions")
        .object_ids(vec![account])
        .build();
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(account))
        .key(key)
        .digest(RequestDigest::route_only(&call)?)
        .call(call)
        .received_at(received_at)
        .build())
}

fn ended_sessions(outcome: &RecordedOutcome) -> anyhow::Result<EndedSessions> {
    let mut parts = outcome.result_ids.split(Uuid::is_nil);
    let (Some(live), Some(idle), Some(cli)) = (parts.next(), parts.next(), parts.next()) else {
        anyhow::bail!("saved session end is missing credential groups");
    };
    let mut sessions = [live, idle].concat();
    sessions.sort_unstable();
    Ok(EndedSessions::builder()
        .sessions(sessions)
        .browsers(live.len() as u64)
        .cli_sign_ins(cli.len() as u64)
        .tokens(parts.next().map_or(0, |ids| ids.len() as u64))
        .build())
}

async fn end_other_browsers(
    transaction: &DatabaseTransaction,
    input: &SessionEndInput,
    before: Option<DateTime<FixedOffset>>,
    now: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<FixedOffset>)>, SessionError> {
    let (method, reason) = input.reason.session_filter();
    let end = EndOthers::builder()
        .account(input.account_id)
        .except(input.except)
        .method(method)
        .lorebay_issued(matches!(input.reason, SessionsEnd::PasskeyRemoved))
        .signed_in_before(before)
        .ended_at(now.fixed_offset())
        .reason(reason)
        .build();
    let repository = SessionRepository::builder().connection(transaction).build();
    if let Some(kept) = input.except
        && matches!(
            input.reason,
            SessionsEnd::PasswordChanged | SessionsEnd::PasswordRecovered
        )
    {
        // Credential cleanup takes the same session locks in ID order.
        repository.lock_open_for_account(input.account_id).await?;
        repository.clear_proof(input.account_id, kept).await?;
    }
    Ok(repository.end_others(&end).await?)
}

async fn end_cli_sessions(
    transaction: &DatabaseTransaction,
    account: account::Model,
    now: DateTime<Utc>,
    cli: Option<(CliSignInEndReason, Vec<Uuid>)>,
    before: Option<DateTime<FixedOffset>>,
) -> Result<Vec<Uuid>, SessionError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account_id = account.id;
    let signed_out = before.unwrap_or_else(|| now.fixed_offset());
    let Some((cli_reason, ids)) = cli else {
        return Ok(Vec::new());
    };
    if account
        .signed_out_before
        .is_none_or(|cutoff| cutoff < signed_out)
    {
        let mut update: account::ActiveModel = account.into();
        update.signed_out_before = Set(Some(signed_out));
        accounts.update(update).await?;
    }
    delete_approved_device_requests(transaction, account_id, before).await?;
    Ok(end_person_sign_ins(transaction, &ids, now.timestamp_millis(), cli_reason).await?)
}

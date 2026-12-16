use chrono::{DateTime, Utc};
use lorebay_core::{AccountCall, CliSignInEndReason, WriteOperation};
use sea_orm::{DatabaseTransaction, Set};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::events::{AccountEvent, AccountEventKind, append_account_event};
use super::{AccountInbound, InboundError};
use crate::domain::account_deletion::refuse_deleted_account;
use crate::domain::session::{SessionError, session_idle_cutoff};
use crate::domain::session_end::sign_out_metadata;
use crate::domain::tenant_deletion::end_person_sign_ins;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::account;
use crate::repository::account::AccountRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::{EndOthers, SESSION_ID_BATCH_SIZE, SessionRepository};

/// The sign-in event that ends an account's sessions.
#[derive(Clone, Debug)]
pub enum SessionsEnd {
    IdentityUnlinked { provider: String },
    PasskeyRemoved,
    PasswordChanged,
    PasswordRecovered,
    SignedOutElsewhere,
}

/// The browser session IDs and count of CLI sign-ins ended in the write.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EndedSessions {
    pub sessions: Vec<Uuid>,
    pub cli_sign_ins: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionEndInput {
    pub account_id: Uuid,
    pub except: Option<Uuid>,
    pub reason: SessionsEnd,
    pub call: Option<AccountCall>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionEndDetail {
    pub sessions: Vec<Uuid>,
    pub live_sessions: Vec<Uuid>,
    pub cli_sign_in_ids: Vec<Uuid>,
}

impl AccountInbound {
    /// Ends the account's sessions according to the reason, keeping the browser session named by `except`.
    pub async fn delete_account_sessions(
        &self,
        account: Uuid,
        except: Option<Uuid>,
        reason: SessionsEnd,
    ) -> Result<EndedSessions, InboundError> {
        let transaction = self.state.database.begin_write().await?;
        let result = self
            .prepare_session_end(
                &transaction,
                SessionEndInput {
                    account_id: account,
                    except,
                    reason,
                    call: None,
                },
            )
            .await
            .map(|prepared| {
                let value = EndedSessions {
                    sessions: prepared.value.sessions.clone(),
                    cli_sign_ins: prepared.value.cli_sign_in_ids.len() as u64,
                };
                prepared.with_value(value)
            })
            .map_err(|error| match error {
                SessionError::AccountDeleted => InboundError::AccountDeleted,
                SessionError::NotFound => InboundError::NotFound,
                error => InboundError::Internal(error.into()),
            });
        finish_write(
            &self.state.library,
            transaction,
            result,
            "end account sessions",
        )
        .await
    }

    pub(crate) async fn prepare_session_end(
        &self,
        transaction: &DatabaseTransaction,
        input: SessionEndInput,
    ) -> Result<PreparedWrite<SessionEndDetail>, SessionError> {
        let SessionEndInput {
            account_id,
            except,
            reason,
            call,
        } = input;
        let account = self
            .lock_session_account(transaction, account_id, call.as_ref())
            .await?;

        let now = DateTime::<Utc>::from(self.state.clock.now());
        let ended_at = now.fixed_offset();
        let (method, end_reason) = reason.session_filter();
        let end = EndOthers::builder()
            .account(account_id)
            .except(except)
            .method(method)
            .ended_at(ended_at)
            .reason(end_reason)
            .build();
        let ended = SessionRepository::builder()
            .connection(transaction)
            .build()
            .end_others(&end)
            .await?;
        let cutoff = session_idle_cutoff(now.timestamp_millis())?;
        let live_sessions = ended
            .iter()
            .filter(|(_, last_used)| *last_used > cutoff)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        if call.is_some() && live_sessions.is_empty() {
            return Err(SessionError::OnlyBrowser);
        }
        let sessions = ended.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let history = RefreshTokenHistoryRepository::builder()
            .connection(transaction)
            .build();
        for batch in sessions.chunks(SESSION_ID_BATCH_SIZE) {
            history.delete_by_sessions(batch).await?;
        }

        let cli_sign_in_ids =
            end_cli_sessions(transaction, account, now, reason.cli_end_reason()).await?;

        let mut event = reason.into_event(account_id, now);
        if let Some(session_id) = except.filter(|_| call.is_some()) {
            event.metadata = sign_out_metadata(
                transaction,
                account_id,
                session_id,
                !cli_sign_in_ids.is_empty(),
            )
            .await?;
        }
        append_account_event(&self.state.library, transaction, event).await?;
        Ok(PreparedWrite::empty(SessionEndDetail {
            sessions,
            live_sessions,
            cli_sign_in_ids,
        }))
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
        refuse_deleted_account(transaction, account_id).await?;
        if call.is_some() {
            self.state
                .library
                .allow_account_write(transaction, account_id, WriteOperation::DeleteSession)
                .await??;
        }

        Ok(account)
    }
}

impl SessionsEnd {
    const fn cli_end_reason(&self) -> Option<CliSignInEndReason> {
        match self {
            Self::PasswordRecovered => Some(CliSignInEndReason::Recovered),
            Self::SignedOutElsewhere => Some(CliSignInEndReason::SignedOutElsewhere),
            Self::IdentityUnlinked { .. } | Self::PasskeyRemoved | Self::PasswordChanged => None,
        }
    }

    fn session_filter(&self) -> (Option<&str>, &'static str) {
        match self {
            Self::IdentityUnlinked { provider } => (Some(provider), "identity_unlinked"),
            Self::PasskeyRemoved => (Some("passkey"), "passkey_removed"),
            Self::PasswordChanged => (None, "password_changed"),
            Self::PasswordRecovered => (None, "recovered"),
            Self::SignedOutElsewhere => (None, "signed_out_elsewhere"),
        }
    }

    fn into_event(self, account_id: Uuid, now: DateTime<Utc>) -> AccountEvent {
        let mut metadata = Map::new();
        let kind = match self {
            Self::IdentityUnlinked { provider } => {
                metadata.insert("provider".into(), Value::String(provider));
                AccountEventKind::IdentityUnlinked
            }
            Self::PasskeyRemoved => AccountEventKind::PasskeyRemoved,
            Self::PasswordChanged => AccountEventKind::PasswordChanged,
            Self::PasswordRecovered => {
                metadata.insert("via".into(), Value::String("recovery".into()));
                AccountEventKind::PasswordChanged
            }
            Self::SignedOutElsewhere => AccountEventKind::SignedOutElsewhere,
        };
        AccountEvent::builder()
            .account_id(account_id)
            .operation("DeleteSession")
            .kind(kind)
            .metadata(metadata)
            .occurred_at(now)
            .build()
    }
}

async fn end_cli_sessions(
    transaction: &DatabaseTransaction,
    account: account::Model,
    now: DateTime<Utc>,
    cli_reason: Option<CliSignInEndReason>,
) -> Result<Vec<Uuid>, SessionError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account_id = account.id;
    let ended_at = now.fixed_offset();
    let Some(cli_reason) = cli_reason else {
        return Ok(Vec::new());
    };
    if account
        .signed_out_before
        .is_none_or(|cutoff| cutoff < ended_at)
    {
        let mut update: account::ActiveModel = account.into();
        update.signed_out_before = Set(Some(ended_at));
        accounts.update(update).await?;
    }
    let ids = PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_account_for_no_key_update(account_id)
        .await?;
    Ok(end_person_sign_ins(transaction, &ids, now.timestamp_millis(), cli_reason).await?)
}

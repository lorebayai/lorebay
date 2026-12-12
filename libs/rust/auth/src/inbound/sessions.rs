use chrono::{DateTime, Utc};
use lorebay_core::CliSignInEndReason;
use sea_orm::{DatabaseTransaction, Set};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::events::{AccountEvent, AccountEventKind, append_account_event};
use super::{AccountInbound, InboundError};
use crate::domain::account_deletion::refuse_deleted_account;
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
            .prepare_session_end(&transaction, account, except, reason)
            .await;
        finish_write(
            &self.state.library,
            transaction,
            result,
            "end account sessions",
        )
        .await
    }

    async fn prepare_session_end(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        except: Option<Uuid>,
        reason: SessionsEnd,
    ) -> Result<PreparedWrite<EndedSessions>, InboundError> {
        let accounts = AccountRepository::builder().connection(transaction).build();
        let account = accounts
            .lock_for_no_key_update(account_id)
            .await?
            .ok_or(InboundError::NotFound)?;
        refuse_deleted_account(transaction, account_id).await?;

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
        let history = RefreshTokenHistoryRepository::builder()
            .connection(transaction)
            .build();
        for batch in ended.chunks(SESSION_ID_BATCH_SIZE) {
            history.delete_by_sessions(batch).await?;
        }

        let cli_sign_ins = if let Some(cli_reason) = reason.cli_end_reason() {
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
            let ended =
                end_person_sign_ins(transaction, &ids, now.timestamp_millis(), cli_reason).await?;
            u64::try_from(ended.len()).unwrap_or(u64::MAX)
        } else {
            0
        };

        let event = reason.into_event(account_id, now);
        append_account_event(&self.state.library, transaction, event).await?;
        let ended = EndedSessions::builder()
            .sessions(ended)
            .cli_sign_ins(cli_sign_ins)
            .build();
        Ok(PreparedWrite::empty(ended))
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

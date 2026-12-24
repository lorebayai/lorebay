use chrono::{DateTime, Utc};
use lorebay_core::{Event, LibraryState, WriteOperation, WriteOutcome};
use sea_orm::DatabaseTransaction;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{AccountInbound, InboundError};
use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::repository::account::AccountRepository;

/// A sign-in event the platform reports that ends nothing.
#[derive(Clone, Debug)]
pub enum LinkedEvent {
    IdentityLinked { provider: String },
    PasskeyAdded,
}

/// A linked identity or added passkey, with the browser and operating system if known.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SignInEvent {
    pub event: LinkedEvent,
    #[builder(default = None)]
    pub browser: Option<String>,
    #[builder(default = None)]
    pub system: Option<String>,
}

impl AccountInbound {
    /// Records a newly linked identity or passkey and leaves sessions live.
    pub async fn add_account_event(
        &self,
        account: Uuid,
        event: SignInEvent,
    ) -> Result<(), InboundError> {
        let transaction = self.state.database.begin_write().await?;
        let result = self
            .prepare_account_event(&transaction, account, event)
            .await;
        finish_write(&self.state.library, transaction, result, "account event").await
    }

    /// Records a newly linked identity or passkey inside the Host's write and leaves sessions live.
    /// Finish the write with the returned records or roll back on error.
    pub async fn add_account_event_in_write(
        &self,
        transaction: &DatabaseTransaction,
        account: Uuid,
        event: SignInEvent,
    ) -> Result<WriteOutcome<()>, InboundError> {
        self.prepare_account_event(transaction, account, event)
            .await
            .map(PreparedWrite::into_outcome)
    }

    async fn prepare_account_event(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        event: SignInEvent,
    ) -> Result<PreparedWrite<()>, InboundError> {
        AccountRepository::builder()
            .connection(transaction)
            .build()
            .lock_key_share(account_id)
            .await?
            .ok_or(InboundError::NotFound)?;
        refuse_inactive_account(transaction, account_id).await?;

        let mut metadata = Map::new();
        let kind = match event.event {
            LinkedEvent::IdentityLinked { provider } => {
                metadata.insert("provider".into(), Value::String(provider));
                AccountEventKind::IdentityLinked
            }
            LinkedEvent::PasskeyAdded => AccountEventKind::PasskeyAdded,
        };
        if let Some(browser) = event.browser {
            metadata.insert("browser".into(), Value::String(browser));
        }
        if let Some(system) = event.system {
            metadata.insert("system".into(), Value::String(system));
        }

        let event = AccountEvent::builder()
            .account_id(account_id)
            .operation("AddAccountEvent")
            .kind(kind)
            .metadata(metadata)
            .occurred_at(DateTime::<Utc>::from(self.state.clock.now()))
            .build();
        append_account_event(&self.state.library, transaction, event).await?;
        let record = account_scoped_record(
            WriteOperation::AddAccountEvent,
            account_id,
            "account",
            account_id,
        );
        Ok(PreparedWrite::records((), vec![record]))
    }
}

/// An account's own event kinds, each at schema version 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccountEventKind {
    EmailChanged,
    IdentityLinked,
    IdentityUnlinked,
    PasskeyAdded,
    PasskeyRemoved,
    PasswordChanged,
    SignedIn,
    SignedOut,
    SignedOutElsewhere,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountEvent {
    pub(crate) account_id: Uuid,
    pub(crate) operation: &'static str,
    pub(crate) kind: AccountEventKind,
    #[builder(default = Map::new())]
    pub(crate) metadata: Map<String, Value>,
    pub(crate) occurred_at: DateTime<Utc>,
}

/// Appends one account event in the write's transaction. The caller commits through `finish_write`.
pub(crate) async fn append_account_event(
    library: &LibraryState,
    transaction: &DatabaseTransaction,
    event: AccountEvent,
) -> anyhow::Result<Uuid> {
    let id = Uuid::now_v7();
    let event = Event::builder()
        .id(id)
        .kind(event.kind.name())
        .schema_version(1_i16)
        .operation(event.operation)
        .occurred_at(event.occurred_at)
        .account_id(Some(event.account_id))
        .metadata(event.metadata)
        .build();
    library.events().append(transaction, &[event]).await?;
    Ok(id)
}

impl AccountEventKind {
    const fn name(self) -> &'static str {
        match self {
            Self::EmailChanged => "account.email_changed",
            Self::IdentityLinked => "account.identity_linked",
            Self::IdentityUnlinked => "account.identity_unlinked",
            Self::PasskeyAdded => "account.passkey_added",
            Self::PasskeyRemoved => "account.passkey_removed",
            Self::PasswordChanged => "account.password_changed",
            Self::SignedIn => "account.signed_in",
            Self::SignedOut => "account.signed_out",
            Self::SignedOutElsewhere => "account.signed_out_elsewhere",
        }
    }
}

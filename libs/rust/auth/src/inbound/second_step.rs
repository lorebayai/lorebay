use chrono::{DateTime, SubsecRound as _, Utc};
use lorebay_core::{WriteOperation, WriteOutcome};
use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{AccountInbound, EndedSessions, InboundError};
use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::session::session_idle_cutoff;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::session;
use crate::repository::account::AccountRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::{SESSION_ID_BATCH_SIZE, SessionRepository};
use crate::token_verifier::{QualifyingSignIn, is_own_passkey, qualifying_sign_in};

const END_REASON: &str = "second_step";

/// How a browser session passed the account store's second step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecondStepPass {
    /// A current code at the step; ends the account's other browser sessions that have not passed.
    Passed,
    /// The first code of a new authenticator; ends every other browser session.
    SetUp,
}

/// The session `change_session` marked, and what that ended.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ChangedSession {
    pub session: BrowserSession,
    /// `None` where the call recorded nothing.
    pub ended: Option<EndedSessions>,
}

/// One browser's sign-in.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BrowserSession {
    pub id: Uuid,
    pub method: String,
    pub signed_in_at: DateTime<Utc>,
    pub qualifying_sign_in: Option<QualifyingSignIn>,
    pub second_step_passed_at: Option<DateTime<Utc>>,
    pub ended: bool,
}

impl AccountInbound {
    /// Records that a browser session passed the second step and ends the sessions the pass rules out.
    /// A `Passed` for a session that already holds a time records nothing.
    pub async fn change_session(
        &self,
        account: Uuid,
        session: Uuid,
        pass: SecondStepPass,
    ) -> Result<ChangedSession, InboundError> {
        let transaction = self.state.database.begin_write().await?;
        let result = self
            .prepare_session_change(&transaction, account, session, pass)
            .await;
        finish_write(&self.state.library, transaction, result, "change session").await
    }

    /// `change_session` inside the Host's write.
    /// Finish the write with the returned records or roll back on error.
    pub async fn change_session_in_write(
        &self,
        transaction: &DatabaseTransaction,
        account: Uuid,
        session: Uuid,
        pass: SecondStepPass,
    ) -> Result<WriteOutcome<ChangedSession>, InboundError> {
        self.prepare_session_change(transaction, account, session, pass)
            .await
            .map(PreparedWrite::into_outcome)
    }

    async fn prepare_session_change(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        session_id: Uuid,
        pass: SecondStepPass,
    ) -> Result<PreparedWrite<ChangedSession>, InboundError> {
        // Lock order: the account row, then its open sessions together in ID order. Credential
        // cleanup shares the account lock and takes sessions by ID, so one alone first deadlocks.
        AccountRepository::builder()
            .connection(transaction)
            .build()
            .lock_for_no_key_update(account_id)
            .await?
            .ok_or(InboundError::NotFound)?;
        refuse_inactive_account(transaction, account_id).await?;
        let sessions = SessionRepository::builder().connection(transaction).build();
        let open = sessions.lock_open_for_account(account_id).await?;

        let now = DateTime::<Utc>::from(self.state.clock.now()).trunc_subsecs(3);
        let idle_cutoff =
            session_idle_cutoff(now.timestamp_millis(), self.state.settings.browser_idle)?;
        let target = open
            .iter()
            .find(|row| row.id == session_id && row.last_used_at > idle_cutoff)
            .ok_or(InboundError::NotFound)?;
        let mut changed = BrowserSession::from(target);
        if pass == SecondStepPass::Passed && changed.second_step_passed_at.is_some() {
            return Ok(PreparedWrite::empty(
                ChangedSession::builder()
                    .session(changed)
                    .ended(None)
                    .build(),
            ));
        }
        sessions
            .mark_second_step(session_id, now.fixed_offset())
            .await?;
        changed.second_step_passed_at = Some(now);

        let others: Vec<_> = open
            .iter()
            .filter(|row| row.id != session_id && pass.ends(row))
            .collect();
        let ended = end_for_step(transaction, &others, now, idle_cutoff).await?;
        let record = account_scoped_record(
            WriteOperation::ChangeSession,
            account_id,
            "account",
            account_id,
        );
        let value = ChangedSession::builder()
            .session(changed)
            .ended(Some(ended))
            .build();
        Ok(PreparedWrite::records(value, vec![record]))
    }
}

impl SecondStepPass {
    fn ends(self, other: &session::Model) -> bool {
        match self {
            Self::Passed => other.second_step_passed_at.is_none() && !is_own_passkey(other),
            Self::SetUp => true,
        }
    }
}

impl From<&session::Model> for BrowserSession {
    fn from(row: &session::Model) -> Self {
        Self::builder()
            .id(row.id)
            .method(row.method.clone())
            .signed_in_at(row.signed_in_at.to_utc())
            .qualifying_sign_in(qualifying_sign_in(row))
            .second_step_passed_at(row.second_step_passed_at.map(|at| at.to_utc()))
            .ended(row.ended_at.is_some())
            .build()
    }
}

async fn end_for_step(
    transaction: &DatabaseTransaction,
    others: &[&session::Model],
    now: DateTime<Utc>,
    idle_cutoff: DateTimeWithTimeZone,
) -> Result<EndedSessions, InboundError> {
    let ids: Vec<_> = others.iter().map(|row| row.id).collect();
    SessionRepository::builder()
        .connection(transaction)
        .build()
        .end_listed(&ids, now.fixed_offset(), END_REASON)
        .await?;
    let history = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build();
    for batch in ids.chunks(SESSION_ID_BATCH_SIZE) {
        history.delete_by_sessions(batch).await?;
    }
    let browsers = others
        .iter()
        .filter(|row| row.last_used_at > idle_cutoff)
        .count();
    Ok(EndedSessions::builder()
        .sessions(ids)
        .browsers(browsers as u64)
        .cli_sign_ins(0_u64)
        .tokens(0_u64)
        .build())
}

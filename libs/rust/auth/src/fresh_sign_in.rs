use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall, claim_write,
};
use sea_orm::DatabaseTransaction;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::caller::SignedInAccount;
use crate::domain::session::session_is_live;
use crate::domain::stored::stored_id;
use crate::repository::account::AccountRepository;
use crate::repository::session::SessionRepository;
use crate::{AuthProblem, AuthState, PersonAccount, PersonSignIn, VerifiedCaller};

/// Use IDs from an authenticated caller extractor. The check reads the session's time from the database.
#[derive(Clone, Copy, Debug)]
pub struct FreshCaller {
    account_id: Uuid,
    session_id: Option<Uuid>,
}

impl TryFrom<&VerifiedCaller> for FreshCaller {
    type Error = AuthProblem;

    fn try_from(caller: &VerifiedCaller) -> Result<Self, Self::Error> {
        let caller = caller.person()?;
        let account_id = stored_id(&caller.account_id).ok_or_else(AuthProblem::unauthorized)?;
        let session_id = match &caller.sign_in {
            PersonSignIn::Cli(_) => None,
            PersonSignIn::Session(id) => Some(stored_id(id).ok_or_else(AuthProblem::unauthorized)?),
        };
        Ok(Self {
            account_id,
            session_id,
        })
    }
}

impl From<&PersonAccount> for FreshCaller {
    fn from(caller: &PersonAccount) -> Self {
        Self {
            account_id: caller.account_id,
            session_id: caller.cli_tenant_id.is_none().then_some(caller.session_id),
        }
    }
}

impl From<&SignedInAccount> for FreshCaller {
    fn from(caller: &SignedInAccount) -> Self {
        Self {
            account_id: caller.account_id,
            session_id: Some(caller.session_id),
        }
    }
}

/// The idempotency key and resolved call for a write that asks for a fresh sign-in.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FreshWrite {
    pub key: IdempotencyKey,
    pub call: RouteCall,
    /// Every non-ID path, query and body input. With a secret body, use `None` and take no other input outside `call`.
    pub request: Option<Value>,
}

/// The claimed transaction or the committed outcome of a keyed write.
#[derive(Debug)]
pub enum FreshClaim {
    /// Rolled back. Return the recorded outcome after route authorization, without one-time secrets.
    Recorded(RecordedOutcome),
    /// Run Core's effect with `LibraryState::run_write_in_transaction`. Standalone hosts record the outcome and use `Database::commit_write`.
    Run(DatabaseTransaction, FreshRun),
}

impl AuthState {
    /// Claims the key, then requires a live, fresh browser session for a first execution.
    pub async fn claim_fresh_write(
        &self,
        caller: &FreshCaller,
        write: &FreshWrite,
    ) -> Result<FreshClaim, AuthProblem> {
        let digest = match &write.request {
            Some(request) => RequestDigest::of(&write.call, request),
            None => RequestDigest::route_only(&write.call),
        }
        .map_err(anyhow::Error::from)?;
        let keyed = KeyedWrite::builder()
            .caller(IdempotencyCaller::Account(caller.account_id))
            .key(write.key)
            .call(write.call.clone())
            .digest(digest)
            .received_at(self.clock.now())
            .build();
        let transaction = self
            .database
            .begin_write()
            .await
            .map_err(anyhow::Error::from)?;
        let result = async {
            let claim = claim_write(&transaction, &keyed).await?;
            if matches!(claim, Claim::Fresh(_))
                && !caller
                    .is_fresh(self, Some(&transaction), self.config.fresh_sign_in_for)
                    .await?
            {
                return Err(AuthProblem::fresh_sign_in_required());
            }
            Ok(claim)
        }
        .await;
        let outcome = match result {
            Ok(Claim::Fresh(run)) => return Ok(FreshClaim::Run(transaction, run)),
            Ok(Claim::Recorded(outcome)) => Ok(FreshClaim::Recorded(outcome)),
            Err(error) => Err(error),
        };
        transaction.rollback().await.map_err(anyhow::Error::from)?;
        outcome
    }
}

impl FreshCaller {
    pub(crate) async fn is_fresh_for_cli_code(
        &self,
        state: &AuthState,
        transaction: Option<&DatabaseTransaction>,
    ) -> anyhow::Result<bool> {
        self.is_fresh(state, transaction, state.config.cli_code_sign_in_within)
            .await
    }

    async fn is_fresh(
        &self,
        state: &AuthState,
        transaction: Option<&DatabaseTransaction>,
        window: Duration,
    ) -> anyhow::Result<bool> {
        let Some(id) = self.session_id else {
            return Ok(false);
        };
        let row = if let Some(transaction) = transaction {
            // Account deletion locks the account before ending its sessions.
            AccountRepository::builder()
                .connection(transaction)
                .build()
                .lock_key_share(self.account_id)
                .await?;
            SessionRepository::builder()
                .connection(transaction)
                .build()
                .lock_for_no_key_update(id)
                .await?
        } else {
            SessionRepository::builder()
                .connection(state.database.connection())
                .build()
                .by_id(id)
                .await?
        };
        let now = DateTime::<Utc>::from(state.clock.now());
        let Some(row) = row.filter(|row| row.account_id == self.account_id) else {
            return Ok(false);
        };
        Ok(!window.is_zero()
            && session_is_live(&row, now.timestamp_millis())?
            && row
                .qualifying_signed_in_at
                .is_some_and(|at| (now - at.to_utc()).to_std().is_ok_and(|age| age <= window)))
    }
}

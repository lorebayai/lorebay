use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_core::{CallerError, FreshAction, FreshAsk, FreshNeed};
use lorebay_http::{
    Claim, FreshRun, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall, claim_write,
};
use lorebay_messages::Catalogs;
use lorebay_types::{Clock, HashKey, Secret};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Settings;
use crate::caller::SignedInAccount;
use crate::domain::person_sign_in::cli_sign_in_is_live;
use crate::domain::session::session_is_live;
use crate::domain::stored::stored_id;
use crate::entity::{person_sign_in, session};
use crate::repository::account::AccountRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::session::SessionRepository;
use crate::{AuthProblem, AuthState, PersonAccount, PersonSignIn, VerifiedCaller};

mod challenge;

use challenge::ChallengeVia;
pub(crate) use challenge::{FreshChallenge, MAX_CHALLENGE_BYTES};

/// Use IDs from an authenticated caller extractor. The check reads the session's time from the database.
#[derive(Clone, Copy, Debug)]
pub struct FreshCaller {
    pub(crate) account_id: Uuid,
    pub(crate) sign_in: FreshSignIn,
}

impl TryFrom<&VerifiedCaller> for FreshCaller {
    type Error = AuthProblem;

    fn try_from(caller: &VerifiedCaller) -> Result<Self, Self::Error> {
        let caller = caller.person()?;
        let account_id = stored_id(&caller.account_id).ok_or_else(AuthProblem::unauthorized)?;
        let sign_in = match &caller.sign_in {
            PersonSignIn::Token(token) => {
                return Err(lorebay_core::CallerError::Refused(token.control()).into());
            }
            PersonSignIn::Cli(id) => {
                FreshSignIn::Cli(stored_id(id).ok_or_else(AuthProblem::unauthorized)?)
            }
            PersonSignIn::Session(id) => {
                FreshSignIn::Browser(stored_id(id).ok_or_else(AuthProblem::unauthorized)?)
            }
        };
        Ok(Self {
            account_id,
            sign_in,
        })
    }
}

impl From<&PersonAccount> for FreshCaller {
    fn from(caller: &PersonAccount) -> Self {
        Self {
            account_id: caller.account_id,
            sign_in: if caller.cli_tenant_id.is_none() {
                FreshSignIn::Browser(caller.session_id)
            } else {
                FreshSignIn::Cli(caller.session_id)
            },
        }
    }
}

impl From<&SignedInAccount> for FreshCaller {
    fn from(caller: &SignedInAccount) -> Self {
        Self {
            account_id: caller.account_id,
            sign_in: FreshSignIn::Browser(caller.session_id),
        }
    }
}

/// The idempotency key and resolved call for a write that asks for a fresh sign-in.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FreshWrite<'a> {
    pub key: IdempotencyKey,
    pub call: RouteCall,
    /// Every non-ID path, query and body input. With a secret body, use `None` and take no other input outside `call`.
    pub request: Option<Value>,
    pub action: FreshAction<'a>,
}

/// The claimed transaction or the committed outcome of a keyed write.
#[derive(Debug)]
pub enum FreshClaim {
    /// Rolled back. Return the recorded outcome after route authorization, without one-time secrets.
    Recorded(RecordedOutcome),
    /// Run Core's effect with `LibraryState::run_write_in_transaction`. Standalone hosts record the outcome and use `Database::commit_write`.
    Run(DatabaseTransaction, FreshRun),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum FreshSignIn {
    Browser(Uuid),
    Cli(Uuid),
    None,
}

#[derive(Clone, Copy)]
pub(crate) struct FreshParts<'a> {
    pub(crate) hash_key: &'a HashKey,
    pub(crate) window: Duration,
    pub(crate) cli_code_window: Duration,
    /// The idle limits and the challenge's lifetime, present even without a time window.
    pub(crate) limits: &'a Settings,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) catalogs: &'a Catalogs,
    pub(crate) cut_label: usize,
}

#[derive(Debug)]
pub(crate) enum Freshness {
    Fresh,
    Stale(CallerError),
}

impl Freshness {
    fn stale(challenge: Option<Secret<String>>) -> Self {
        Self::Stale(CallerError::FreshSignInRequired { challenge })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum AuthTimeProof {
    Claim(Option<i64>),
    Waived,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum FreshProof {
    Hosted {
        now: i64,
        qualifying_at: Option<i64>,
        auth_time: AuthTimeProof,
        /// `sign_in.advanced.clock.step_skew`.
        step_skew: Duration,
    },
    Password(i64),
}

impl AuthState {
    /// Claims the key, then requires a live sign-in fresh enough for a first execution.
    pub async fn claim_fresh_write(
        &self,
        caller: &FreshCaller,
        write: &FreshWrite<'_>,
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
            if matches!(claim, Claim::Fresh(_)) {
                let ask = FreshAsk {
                    need: FreshNeed::Write(&keyed),
                    action: write.action,
                };
                if let Freshness::Stale(error) =
                    freshness(self.fresh_parts(), &transaction, caller, ask, true).await?
                {
                    return Err(AuthProblem::from(error));
                }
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

    pub(crate) fn fresh_parts(&self) -> FreshParts<'_> {
        FreshParts {
            hash_key: &self.identity.hash_key,
            window: self.settings.fresh_sign_in_for,
            cli_code_window: self.settings.cli_code_sign_in_within,
            limits: &self.identity.settings,
            clock: self.clock.as_ref(),
            catalogs: &self.library.settings().catalogs,
            cut_label: self.library.settings().core.texts.cut_label,
        }
    }
}

impl FreshCaller {
    pub(crate) async fn cli_step_freshness(
        &self,
        state: &AuthState,
        transaction: &DatabaseTransaction,
        challenge: &str,
    ) -> anyhow::Result<Freshness> {
        let Some(row) = self.browser_session(transaction, true).await? else {
            return Ok(Freshness::stale(None));
        };
        let now = DateTime::<Utc>::from(state.clock.now());
        if !session_is_live(&row, now.timestamp_millis(), state.settings.browser_idle)? {
            return Ok(Freshness::stale(None));
        }
        let window = state.settings.fresh_sign_in_for;
        if window.is_zero() {
            return Ok(if row.fresh_challenge.as_deref() == Some(challenge) {
                Freshness::Fresh
            } else {
                Freshness::stale(Some(Secret::from(challenge.to_owned())))
            });
        }
        Ok(if within_window(row.proved_at, now, window) {
            Freshness::Fresh
        } else {
            Freshness::stale(None)
        })
    }

    pub(crate) async fn is_fresh_for_cli_code(
        &self,
        state: &AuthState,
        transaction: Option<&DatabaseTransaction>,
    ) -> anyhow::Result<bool> {
        let parts = state.fresh_parts();
        let row = if let Some(transaction) = transaction {
            self.browser_session(transaction, true).await?
        } else {
            self.browser_session(state.database.connection(), false)
                .await?
        };
        let now = DateTime::<Utc>::from(parts.clock.now());
        match row {
            Some(row)
                if session_is_live(&row, now.timestamp_millis(), parts.limits.browser_idle)? =>
            {
                Ok(within_window(
                    row.qualifying_signed_in_at,
                    now,
                    parts.cli_code_window,
                ))
            }
            _ => Ok(false),
        }
    }

    pub(crate) async fn browser_session_is_fresh(
        &self,
        parts: FreshParts<'_>,
        connection: &impl ConnectionTrait,
        lock: bool,
    ) -> anyhow::Result<bool> {
        if parts.window.is_zero() {
            return Ok(false);
        }
        let Some(row) = self.browser_session(connection, lock).await? else {
            return Ok(false);
        };
        let now = DateTime::<Utc>::from(parts.clock.now());
        Ok(
            session_is_live(&row, now.timestamp_millis(), parts.limits.browser_idle)?
                && within_window(row.proved_at, now, parts.window),
        )
    }

    pub(crate) async fn browser_session(
        &self,
        connection: &impl ConnectionTrait,
        lock: bool,
    ) -> anyhow::Result<Option<session::Model>> {
        let id = match self.sign_in {
            FreshSignIn::Browser(id) => id,
            FreshSignIn::Cli(_) | FreshSignIn::None => return Ok(None),
        };
        let sessions = SessionRepository::builder().connection(connection).build();
        let row = if lock {
            // Account deletion locks the account before ending its sessions.
            AccountRepository::builder()
                .connection(connection)
                .build()
                .lock_key_share(self.account_id)
                .await?;
            sessions.lock_for_no_key_update(id).await?
        } else {
            sessions.by_id(id).await?
        };
        Ok(row.filter(|row| row.account_id == self.account_id))
    }

    pub(crate) async fn cli_sign_in(
        &self,
        connection: &impl ConnectionTrait,
        lock: bool,
    ) -> anyhow::Result<Option<person_sign_in::Model>> {
        let FreshSignIn::Cli(id) = self.sign_in else {
            return Ok(None);
        };
        let sign_ins = PersonSignInRepository::builder()
            .connection(connection)
            .build();
        let row = if lock {
            AccountRepository::builder()
                .connection(connection)
                .build()
                .lock_key_share(self.account_id)
                .await?;
            sign_ins.lock_for_no_key_update(id).await?
        } else {
            sign_ins.read_by_id(id).await?
        };
        Ok(row.filter(|row| row.account_id == self.account_id))
    }
}

pub(crate) async fn freshness(
    parts: FreshParts<'_>,
    transaction: &DatabaseTransaction,
    caller: &FreshCaller,
    ask: FreshAsk<'_>,
    lock: bool,
) -> anyhow::Result<Freshness> {
    if matches!(caller.sign_in, FreshSignIn::Cli(_)) {
        let Some(row) = caller.cli_sign_in(transaction, lock).await? else {
            return Ok(Freshness::stale(None));
        };
        let now = DateTime::<Utc>::from(parts.clock.now());
        if !cli_sign_in_is_live(&row, now.timestamp_millis(), parts.limits.cli_idle) {
            return Ok(Freshness::stale(None));
        }
        return action_freshness(parts, caller, ask, row.fresh_challenge, now.timestamp());
    }
    let Some(row) = caller.browser_session(transaction, lock).await? else {
        return Ok(Freshness::stale(None));
    };
    let now = DateTime::<Utc>::from(parts.clock.now());
    if !session_is_live(&row, now.timestamp_millis(), parts.limits.browser_idle)? {
        return Ok(Freshness::stale(None));
    }
    if !parts.window.is_zero() {
        return Ok(if within_window(row.proved_at, now, parts.window) {
            Freshness::Fresh
        } else {
            Freshness::stale(None)
        });
    }
    action_freshness(parts, caller, ask, row.fresh_challenge, now.timestamp())
}

fn action_freshness(
    parts: FreshParts<'_>,
    caller: &FreshCaller,
    ask: FreshAsk<'_>,
    bound: Option<String>,
    now: i64,
) -> anyhow::Result<Freshness> {
    let sign_in = match caller.sign_in {
        FreshSignIn::Browser(id) => (id, ChallengeVia::Browser),
        FreshSignIn::Cli(id) => (id, ChallengeVia::Cli),
        FreshSignIn::None => return Ok(Freshness::stale(None)),
    };
    let previous = bound
        .as_deref()
        .and_then(|text| FreshChallenge::open(text, parts.hash_key))
        .filter(|challenge| match sign_in.1 {
            ChallengeVia::Browser => challenge.is_browser(),
            ChallengeVia::Cli => challenge.names_cli(caller.account_id, sign_in.0),
        });
    if let Some(challenge) = &previous
        && challenge.admits(caller.account_id, &ask, (now, parts.cut_label))?
    {
        return Ok(Freshness::Fresh);
    }
    let challenge = FreshChallenge::issue(
        (parts.catalogs, parts.cut_label),
        caller.account_id,
        sign_in,
        &ask,
        (now, parts.limits.step),
    )?;
    let replaced = matches!(sign_in.1, ChallengeVia::Cli)
        && previous.is_some_and(|proof| !proof.same_command(&challenge));
    let challenge = Some(challenge.seal(parts.hash_key)?);
    Ok(if replaced {
        Freshness::Stale(CallerError::CliConfirmationReplaced { challenge })
    } else {
        Freshness::stale(challenge)
    })
}

fn within_window(at: Option<DateTimeWithTimeZone>, now: DateTime<Utc>, window: Duration) -> bool {
    at.is_some_and(|at| (now - at.to_utc()).to_std().is_ok_and(|age| age <= window))
}

/// Binds only while the caller holds the account lock during session creation.
pub(crate) async fn bind_challenge(
    transaction: &DatabaseTransaction,
    hash_key: &HashKey,
    account_id: Uuid,
    text: Option<&Secret<&str>>,
    proof: FreshProof,
) -> Result<Option<String>, DbErr> {
    let Some(text) = text.map(|value| *value.expose()) else {
        return Ok(None);
    };
    let Some(challenge) = FreshChallenge::open(text, hash_key) else {
        return Ok(None);
    };
    let now = match proof {
        FreshProof::Hosted { now, .. } | FreshProof::Password(now) => now,
    };
    if !challenge.names_account(account_id, now) || !proof.qualifies_after(challenge.refused_at()) {
        return Ok(None);
    }
    let sessions = SessionRepository::builder().connection(transaction).build();
    Ok((!sessions.holds_fresh_challenge(text).await?).then(|| text.to_owned()))
}

impl FreshProof {
    pub(crate) fn qualifies_after(self, refused_at: i64) -> bool {
        let Self::Hosted {
            now,
            qualifying_at,
            auth_time,
            step_skew,
        } = self
        else {
            return true;
        };
        let provider_time = match auth_time {
            AuthTimeProof::Claim(Some(time)) => Some(time),
            AuthTimeProof::Claim(None) => {
                tracing::warn!("Hosted fresh sign-in proof omitted auth_time");
                return false;
            }
            AuthTimeProof::Waived => None,
        };
        let latest = now.saturating_add_unsigned(step_skew.as_secs());
        if provider_time.is_some_and(|at| at > latest)
            || qualifying_at.is_some_and(|at| at > latest)
        {
            tracing::warn!("Hosted fresh sign-in proof is ahead of the server clock");
            return false;
        }
        // A same-second sign-in may predate the refusal.
        provider_time.is_none_or(|at| refused_at < at.min(now))
            && qualifying_at.is_some_and(|at| refused_at < at.min(now))
    }
}

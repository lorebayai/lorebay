use std::iter::once;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::begin_read;
use lorebay_types::{Parts, Secret, unix_millis};
use sea_orm::{DatabaseTransaction, TransactionTrait};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::caller_resolver::{VerifierParts, map_verification_refusal};
use crate::domain::access::{
    AccessError, AgentVerifyContext, PersonSignIn, missing_sign_in_error, save_use, verify_agent,
};
use crate::domain::account_deletion::{refuse_deleted_identity, refuse_inactive_account};
use crate::domain::operator::{has_unmarked_waiting_act_in, record_act_use};
use crate::domain::person_sign_in::{self, LoginError};
use crate::domain::personal_tokens;
use crate::domain::session::{session_idle_cutoff, session_is_live};
use crate::domain::stored::{stored_id, stored_time, wire_time};
use crate::domain::token::{Claims, DecodedToken, TokenKind};
use crate::entity::session;
use crate::oidc_verifier::OutsideToken;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::repository::session::SessionRepository;

/// Checks a bearer token and names its account and session.
pub trait TokenVerifier: Send + Sync {
    fn capabilities(&self) -> TokenVerifierCapabilities;

    /// Returns `Ok(Some)` with the verified account, session, method, audiences and bound tenant for a live token, `Ok(None)` for any other token, or `Err` carrying `CallerError::AccountDeleted`, `CallerError::AgentSignInEnded`, `CallerError::AgentSponsorDeparted`, `CallerError::CliSignInEnded`, `CallerError::SessionEnded`, `TenantError`, or a dependency failure.
    fn verify<'a>(&'a self, bearer: &'a Secret<String>) -> BoxFuture<'a, Result<Option<Verified>>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TokenVerifierCapabilities {
    pub issuers: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Verified {
    #[builder(default = None)]
    pub token: Option<lorebay_core::TokenIdentity>,
    /// Expiry authenticated by the verifier, when the verifier supplies it.
    #[builder(default = None)]
    pub expires_at: Option<DateTime<Utc>>,
    pub account: String,
    pub session: String,
    /// How the session was signed in.
    pub method: String,
    /// The session's immutable qualifying sign-in, when recorded.
    #[builder(default = None)]
    pub qualifying_sign_in: Option<QualifyingSignIn>,
    /// The bases the token is good for: a local token's `aud`; for an outside token, the API base once its own audience matched config.
    pub audiences: Vec<String>,
    /// The tenant the sign-in is bound to; none for a browser session.
    pub tenant: Option<String>,
}

/// When the session's qualifying first-factor sign-in occurred.
#[derive(Clone, Copy, Debug, TypedBuilder)]
pub struct QualifyingSignIn {
    pub at: DateTime<Utc>,
}

pub(crate) fn qualifying_sign_in(session: &session::Model) -> Option<QualifyingSignIn> {
    session
        .qualifying_signed_in_at
        .map(|at| QualifyingSignIn { at: at.to_utc() })
}

/// Requires `Database`, `DatabaseConnection`, `Arc<Identity>`, `Arc<dyn Clock>`, `AgentSignInTimers`, `Released` and `Arc<dyn CallerPolicy>` in `Parts`.
pub fn token_verifier(parts: &Parts) -> Result<Arc<dyn TokenVerifier>> {
    Ok(Arc::new(
        ServerTokenVerifier::builder()
            .parts(VerifierParts::from_parts(parts)?)
            .build(),
    ))
}

pub(crate) const AGENT_SIGN_IN_METHOD: &str = "agent_sign_in";
pub(crate) const CLI_SIGN_IN_METHOD: &str = "cli_sign_in";
pub(crate) const PERSONAL_TOKEN_METHOD: &str = "personal_token";
pub(crate) const PASSKEY_METHOD: &str = "passkey";

/// An outside token may name any method, so a passkey counts only on a session Lorebay issued.
pub(crate) fn is_own_passkey(session: &session::Model) -> bool {
    session.method == PASSKEY_METHOD && session.outside_session.is_none()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ServerTokenVerifier {
    parts: VerifierParts,
}

impl TokenVerifier for ServerTokenVerifier {
    fn capabilities(&self) -> TokenVerifierCapabilities {
        let identity = &self.parts.identity;
        let issuers = once(identity.tokens.issuer())
            .chain(identity.outside_tokens.issuers())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        TokenVerifierCapabilities::builder()
            .issuers(issuers)
            .build()
    }

    fn verify<'a>(&'a self, bearer: &'a Secret<String>) -> BoxFuture<'a, Result<Option<Verified>>> {
        Box::pin(async move {
            if bearer.expose().starts_with("lbt_") {
                return personal_tokens::verify(&self.parts, bearer).await;
            }
            let identity = &self.parts.identity;
            let clock = self.parts.clock.as_ref();
            let claims =
                match identity
                    .tokens
                    .decode(bearer.expose(), clock, identity.settings.clock.skew)
                {
                    Ok(DecodedToken::Live(claims)) => claims,
                    Ok(DecodedToken::Expired(claims)) => {
                        return match claims.kind {
                            TokenKind::AgentSignIn => {
                                refuse_expired_agent_token(&self.parts, claims).await
                            }
                            TokenKind::BrowserSession | TokenKind::PersonSignIn => Ok(None),
                        };
                    }
                    Err(_) => {
                        let Some(token) = identity.outside_tokens.verify(bearer, clock).await?
                        else {
                            return Ok(None);
                        };
                        return verify_outside_session(&self.parts, token).await;
                    }
                };
            match claims.kind {
                TokenKind::PersonSignIn => verify_person_token(&self.parts, claims).await,
                TokenKind::AgentSignIn => verify_agent_token(&self.parts, claims).await,
                TokenKind::BrowserSession => {
                    match verify_browser_session(&self.parts, claims).await {
                        Ok(verified) => Ok(Some(verified)),
                        Err(error) => map_verification_refusal(error),
                    }
                }
            }
        })
    }
}

async fn record_session_use(
    parts: &VerifierParts,
    account_id: Uuid,
    needs_close_use: bool,
    touch: Option<(Uuid, i64)>,
) -> Result<(), LoginError> {
    if needs_close_use {
        record_act_use(
            &parts.database,
            account_id,
            parts.clock.now(),
            parts.org_objectors.as_ref(),
        )
        .await?;
    }
    if let Some((session_id, current)) = touch {
        save_use(&parts.database, async |write| {
            let sessions = SessionRepository::builder().connection(write).build();
            sessions.touch(session_id, stored_time(current)?).await?;
            Ok(())
        })
        .await;
    }
    Ok(())
}

async fn verify_outside_session(
    parts: &VerifierParts,
    token: OutsideToken,
) -> Result<Option<Verified>> {
    let Some(ref session_key) = token.session_key else {
        return Ok(None);
    };
    let transaction = parts.connection.begin().await?;
    let Some(identity) = AccountIdentityRepository::builder()
        .connection(&transaction)
        .build()
        .by_pair(&token.issuer, &token.subject)
        .await?
    else {
        return refuse_missing_outside_identity(&transaction, &token).await;
    };
    let account = identity.account_id;
    if let Err(error) = refuse_inactive_account(&transaction, account).await {
        return map_verification_refusal(error);
    }
    let Some(session) = SessionRepository::builder()
        .connection(&transaction)
        .build()
        .by_outside_session(account, session_key)
        .await?
    else {
        return Ok(None);
    };
    let needs_close_use = has_unmarked_waiting_act_in(&transaction, account).await?;
    transaction.commit().await?;
    let now = unix_millis(parts.clock.now())?;
    let settings = &parts.identity.settings;
    if !session_is_live(&session, now, settings.browser_idle)? {
        return map_verification_refusal(LoginError::SessionEnded);
    }
    let current = settings.browser_use_at(now);
    let touch = (settings.browser_use_at(wire_time(session.last_used_at)) < current)
        .then_some((session.id, current));
    if let Err(error) = record_session_use(parts, account, needs_close_use, touch).await {
        return map_verification_refusal(error);
    }
    Ok(Some(
        Verified::builder()
            .expires_at(Some(token.expires_at))
            .account(account.to_string())
            .session(session.id.to_string())
            .qualifying_sign_in(qualifying_sign_in(&session))
            .method(session.method)
            .audiences(vec![parts.identity.tokens.issuer().to_owned()])
            .tenant(None)
            .build(),
    ))
}

async fn refuse_missing_outside_identity(
    transaction: &DatabaseTransaction,
    token: &OutsideToken,
) -> Result<Option<Verified>> {
    if let Err(error) = refuse_deleted_identity(transaction, &token.issuer, &token.subject).await {
        return map_verification_refusal(error);
    }
    Ok(None)
}

async fn verify_person_token(parts: &VerifierParts, claims: Claims) -> Result<Option<Verified>> {
    let expires_at = i64::try_from(claims.exp)
        .ok()
        .and_then(DateTime::from_timestamp_secs);
    let audiences = claims.aud.clone();
    let claim_tenant = claims.tenant_id.clone();
    let clock = parts.clock.as_ref();
    match person_sign_in::verify(
        &parts.database,
        claims,
        &parts.identity.settings,
        clock,
        parts.org_objectors.as_ref(),
    )
    .await
    {
        Ok(caller) => {
            if claim_tenant.as_deref() != Some(caller.tenant_id.as_str()) {
                return Ok(None);
            }
            let session = match caller.sign_in {
                PersonSignIn::Cli(session) | PersonSignIn::Session(session) => session,
                PersonSignIn::Token(_) => return Ok(None),
            };
            Ok(Some(
                Verified::builder()
                    .expires_at(expires_at)
                    .account(caller.account_id)
                    .session(session)
                    .method(CLI_SIGN_IN_METHOD)
                    .audiences(audiences)
                    .tenant(Some(caller.tenant_id))
                    .build(),
            ))
        }
        Err(error) => map_verification_refusal(error),
    }
}

async fn verify_agent_token(parts: &VerifierParts, claims: Claims) -> Result<Option<Verified>> {
    let expires_at = i64::try_from(claims.exp)
        .ok()
        .and_then(DateTime::from_timestamp_secs);
    let audiences = claims.aud.clone();
    let claim_tenant = claims.tenant_id.clone();
    let ctx = AgentVerifyContext::builder()
        .clock(parts.clock.as_ref())
        .timers(&parts.agent_timers)
        .words(&parts.server_words)
        .identity(parts.identity.as_ref())
        .build();
    match verify_agent(&parts.database, claims, &ctx).await {
        Ok(caller) => {
            if claim_tenant.as_deref() != Some(caller.tenant_id.as_str()) {
                return Ok(None);
            }
            Ok(Some(
                Verified::builder()
                    .expires_at(expires_at)
                    .account(caller.account_id)
                    .session(caller.agent_sign_in_id)
                    .method(AGENT_SIGN_IN_METHOD)
                    .audiences(audiences)
                    .tenant(Some(caller.tenant_id))
                    .build(),
            ))
        }
        Err(error) => map_verification_refusal(error),
    }
}

/// Says why an expired agent token's sign-in is gone only when its org was deleted.
async fn refuse_expired_agent_token(
    parts: &VerifierParts,
    claims: Claims,
) -> Result<Option<Verified>> {
    let Some(account_id) = stored_id(&claims.sub) else {
        return Ok(None);
    };
    let snapshot = begin_read(&parts.connection).await?;
    let refusal = missing_sign_in_error(
        &snapshot,
        account_id,
        claims.tenant_id.as_deref(),
        &parts.agent_timers,
        parts.clock.as_ref(),
    )
    .await;
    match refusal {
        // The account is checked before the Personal namespace, whose token must hear nothing.
        Err(AccessError::AccountDeleted | AccessError::AccountStopped) => Ok(None),
        Ok(refusal) | Err(refusal) => map_verification_refusal(refusal),
    }
}

async fn verify_browser_session(
    parts: &VerifierParts,
    claims: Claims,
) -> Result<Verified, LoginError> {
    if claims.tenant_id.is_some() {
        return Err(LoginError::Unauthorized);
    }
    let account_id = stored_id(&claims.sub).ok_or(LoginError::Unauthorized)?;
    let session_id = stored_id(&claims.sid).ok_or(LoginError::Unauthorized)?;
    let now_sys = parts.clock.now();
    let now = unix_millis(now_sys).map_err(anyhow::Error::from)?;
    let cutoff = session_idle_cutoff(now, parts.identity.settings.browser_idle)?;
    let transaction = parts.connection.begin().await?;
    refuse_inactive_account(&transaction, account_id).await?;
    let repository = SessionRepository::builder()
        .connection(&transaction)
        .build();
    let session = match repository
        .live_session(session_id, cutoff)
        .await?
        .filter(|session| session.account_id == account_id)
    {
        Some(session) => session,
        None => {
            let ended = repository
                .by_id(session_id)
                .await?
                .is_some_and(|row| row.account_id == account_id);
            transaction.commit().await?;
            return Err(if ended {
                LoginError::SessionEnded
            } else {
                LoginError::Unauthorized
            });
        }
    };
    let needs_close_use = has_unmarked_waiting_act_in(&transaction, account_id).await?;
    transaction.commit().await?;
    record_session_use(parts, account_id, needs_close_use, None).await?;
    Ok(Verified::builder()
        .expires_at(
            i64::try_from(claims.exp)
                .ok()
                .and_then(DateTime::from_timestamp_secs),
        )
        .account(session.account_id.to_string())
        .session(session.id.to_string())
        .qualifying_sign_in(qualifying_sign_in(&session))
        .method(session.method)
        .audiences(claims.aud)
        .tenant(None)
        .build())
}

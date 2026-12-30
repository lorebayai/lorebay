use chrono::DateTime;

use lorebay_http::{
    Claim, IdempotencyCaller, IdempotencyError, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall, claim_write,
};
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

use anyhow::{Context, anyhow};
use lorebay_config::SectionsError;
use lorebay_core::{
    CallTarget, Caller, CallerError, CliSignInEndReason, OrgRole, Person, RecordRef, Refs,
    SpaceError, TenantError, TenantKind, Write, WriteOperation, authorize_repeat,
    cli_sign_in_ended, require_live_tenant,
};
use lorebay_database::{Database, DatabaseTimeout, WriteError, begin_read, rolled_back_code};
use lorebay_http::{RateLimitStore, address_key};
use lorebay_storage::KeyProvider;
use lorebay_types::{
    Clock, HashKey, KeysetPosition, LimiterKey, Parts, Secret, SortKey, sha256_hex, unix_millis,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, Query, UnionType};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, Set, TransactionTrait};
use thiserror::Error;
use tokio::spawn;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tracing::warn;
use typed_builder::TypedBuilder;
use url::Url;

use super::access::{
    AccessError, PersonCaller, PersonSignIn, account_has_active_person, active_linked_person,
    linked_caller_person, linked_person, lock_account_link, lock_account_link_deletion_only,
    save_use, tenant_kind,
};
use super::account_deletion::{refuse_deleted_account, refuse_inactive_account};
use super::agents::{holds_current_refresh, is_unattended_run};
use super::authorization::CLI_CLIENT_ID;
use super::client_document::ClientDocumentReads;
use super::mcp_resource;
use super::named_agents::build_keyed_write;
use super::operator::{has_unmarked_waiting_close_in, mark_waiting_close_used_in};
use super::session::session_idle_cutoff;
use super::stored::{millis, require_stored_id, stored_id, stored_time, wire_time};
use super::tenant_deletion::{
    end_agent_sign_ins, end_browser_session, end_locked_browser_session, end_person_sign_ins,
};
use super::token::{
    Claims, LocalTokens, RefreshOwnerKind, SuccessorContext, TokenKind, TokenSubject,
};
use super::write::{PreparedWrite, finish_write};
use super::{primary_key, random_id};
use crate::caller::PersonAccount;
use crate::database_accounts::{DatabaseAccounts, Login, canonical_login};
use crate::entity::person_sign_in::{ActiveModel, Model};
use crate::entity::{agent_sign_in, refresh_token_history, session as session_entity};
use crate::rate_limit::{
    FixedRateLimit, RateLimitError, SIGN_IN_PREFIX, SIGN_IN_USERNAME_PREFIX, check_two_rate_limits,
    hash_key, hit_two_rate_limits,
};
use crate::repository::OAuthClientRepository;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::{PersonSignInRepository, decode_end_reason};
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::SessionRepository;
use crate::{
    AccountStore, AuthState, Config, OrgTenant, OutsideTokens, PasswordTrySettings, Settings,
    SetupLinkUsedCallback,
};

const REFRESH_REUSED_REASON: &str = "refresh_reused";
const SIGNED_OUT_REASON: &str = "signed_out";

/// The account a login names and when its password was set.
pub(super) type PasswordAge = (Uuid, Option<DateTimeWithTimeZone>);

#[derive(Debug, Error)]
pub(crate) enum LoginError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error("{sentence}")]
    AgentSignInEnded { reason: String, sentence: String },
    #[error("{0}")]
    AgentSponsorDeparted(String),
    #[error("{}", cli_sign_in_ended(device, *reason, host, *idle).english())]
    CliSignInEnded {
        device: String,
        reason: CliSignInEndReason,
        host: String,
        /// `sign_in.cli_idle`, which an unused sign-in's sentence states.
        idle: Duration,
    },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid target resource")]
    InvalidTarget,
    #[error("This browser's sign-in ended. Sign in again.")]
    SessionEnded,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("Unauthorized")]
    Unauthorized,
}

impl From<AccessError> for LoginError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentSponsorDeparted(sentence) => Self::AgentSponsorDeparted(sentence),
            AccessError::AgentEnded { reason, sentence } => {
                Self::AgentSignInEnded { reason, sentence }
            }
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Internal(error) => Self::Internal(error),
            AccessError::Tenant(error) => Self::Tenant(error),
            AccessError::Unauthorized => Self::Unauthorized,
        }
    }
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Identity {
    pub(crate) org_tenant: OrgTenant,
    pub(crate) account_store: Arc<dyn AccountStore>,
    #[builder(default = None)]
    pub(crate) database_accounts: Option<Arc<DatabaseAccounts>>,
    pub(crate) tokens: LocalTokens,
    pub(crate) outside_tokens: Arc<OutsideTokens>,
    pub(crate) rate_limits: Arc<dyn RateLimitStore>,
    pub(crate) hash_key: HashKey,
    /// Auth's checked numbers, for the checks that hold no more than this.
    pub(crate) settings: Arc<Settings>,
    #[builder(default = Arc::new(Notify::new()))]
    pub(crate) account_changes: Arc<Notify>,
    pub(crate) password_checks: Arc<Semaphore>,
    pub(crate) client_document_reads: Arc<ClientDocumentReads>,
    #[builder(default = None)]
    pub(crate) setup_link_used: Option<Arc<dyn SetupLinkUsedCallback>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tokens {
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_in: u64,
}

impl Identity {
    /// The server's shared key for opaque purpose-separated hashes.
    pub fn hash_key(&self) -> HashKey {
        self.hash_key.clone()
    }

    /// Opens or creates the wrapped token-signing key; `parts` holds the checked [`Settings`].
    pub async fn new(
        config: &Config,
        issuer: &str,
        parts: &Parts,
        org_tenant: OrgTenant,
    ) -> anyhow::Result<Self> {
        let hash_key = hash_key(config)?;
        let settings = Arc::new(parts.get::<Settings>().context("missing auth Settings")?);
        let tokens = open_local_tokens(config, issuer, parts, settings.provider_timeout).await?;
        let database_accounts = parts.get::<Arc<DatabaseAccounts>>();
        let password_checks = database_accounts
            .as_ref()
            .and_then(|store| store.password_checks())
            .unwrap_or_else(|| Arc::new(Semaphore::new(settings.password.hash.checks_at_once)));
        Ok(Self::builder()
            .hash_key(hash_key)
            .org_tenant(org_tenant)
            .account_store(
                parts
                    .get::<Arc<dyn AccountStore>>()
                    .context("missing AccountStore")?,
            )
            .database_accounts(database_accounts)
            .password_checks(password_checks)
            .tokens(tokens)
            .outside_tokens(Arc::new(OutsideTokens::new(config, &settings)?))
            .client_document_reads(Arc::new(ClientDocumentReads::new(
                settings.app_document.reads_at_once,
            )))
            .rate_limits(
                parts
                    .get::<Arc<dyn RateLimitStore>>()
                    .context("missing RateLimitStore")?,
            )
            .settings(settings)
            .setup_link_used(parts.get::<Arc<dyn SetupLinkUsedCallback>>())
            .build())
    }

    pub(crate) fn address_limit_key(&self, prefix: &str, address: IpAddr) -> LimiterKey {
        self.hash_key
            .limiter_key(prefix, &address_key(address, self.settings.ipv6_group))
    }

    pub(crate) fn username_limit_key(&self, prefix: &str, username: &str) -> LimiterKey {
        self.hash_key.limiter_key(prefix, username)
    }
}

impl Debug for Identity {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("Identity")
    }
}

async fn open_local_tokens(
    config: &Config,
    issuer: &str,
    parts: &Parts,
    provider_timeout: Duration,
) -> anyhow::Result<LocalTokens> {
    let database = parts.get::<Database>().context("missing Database")?;
    let keys = parts
        .get::<Arc<dyn KeyProvider>>()
        .context("missing KeyProvider")?;
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let tokens = LocalTokens::open(
        &database,
        keys.as_ref(),
        issuer,
        clock.as_ref(),
        provider_timeout,
    )
    .await?;
    if let Some(index) = config
        .issuers
        .iter()
        .position(|outside| outside.issuer == tokens.issuer())
    {
        return Err(SectionsError::Invalid {
            key: format!("identity.issuers[{index}].issuer"),
            reason: "must differ from the local token issuer".into(),
        }
        .into());
    }
    Ok(tokens)
}

pub(super) enum PasswordAttemptError {
    CheckedRateLimit(RateLimitError),
    HitRateLimit(RateLimitError),
    Internal(anyhow::Error),
    WrongCredentials,
}

pub(crate) fn holds_passwords(state: &AuthState) -> bool {
    let store = state.identity.account_store.clone();
    store.database_accounts().is_some()
}

pub(super) async fn check_password_attempt(
    state: &AuthState,
    address: IpAddr,
    username: &str,
    password: &Secret<String>,
) -> Result<(LimiterKey, Uuid, Option<PasswordAge>), PasswordAttemptError> {
    let login = canonical_login(username);
    let (address_key, username_key) = password_limit_keys(state, address, username);
    check_two_rate_limits(
        state.identity.rate_limits.as_ref(),
        &address_key,
        &username_key,
    )
    .await
    .map_err(PasswordAttemptError::CheckedRateLimit)?;
    // Read before the check, so it is never newer than the password the check verifies.
    let age = password_age(state, &login)
        .await
        .map_err(|error| PasswordAttemptError::Internal(error.into()))?;
    let slot = Arc::clone(&state.identity.password_checks)
        .acquire_owned()
        .await
        .map_err(|error| PasswordAttemptError::Internal(error.into()))?;
    // The check runs on its own task so a dropped request keeps its slot until the check ends.
    let account_id = spawn(check_in_slot(
        Arc::clone(&state.identity),
        (address_key.clone(), username_key),
        username.to_owned(),
        password.clone(),
        slot,
    ))
    .await
    .map_err(|error| PasswordAttemptError::Internal(error.into()))??;
    let account_id = require_stored_id(&account_id)
        .map_err(|error| PasswordAttemptError::Internal(error.into()))?;
    Ok((address_key, account_id, age))
}

/// The account a login names now and when its password was set.
async fn password_age(state: &AuthState, login: &Login) -> Result<Option<PasswordAge>, DbErr> {
    if !holds_passwords(state) {
        return Ok(None);
    }
    let row = AccountRepository::builder()
        .connection(state.database.connection())
        .build()
        .login_row(login, &state.identity.hash_key)
        .await?;
    Ok(row.map(|(id, _, set_at)| (id, set_at)))
}

/// The keys a password sign-in counts against: the client address, then the login.
pub(super) fn password_limit_keys(
    state: &AuthState,
    address: IpAddr,
    username: &str,
) -> (LimiterKey, LimiterKey) {
    let login = canonical_login(username);
    (
        state.identity.address_limit_key(SIGN_IN_PREFIX, address),
        state
            .identity
            .username_limit_key(SIGN_IN_USERNAME_PREFIX, login.as_str()),
    )
}

pub(super) fn password_address_limit(tries: &PasswordTrySettings) -> FixedRateLimit {
    FixedRateLimit::doubling(
        tries.within,
        tries.per_address,
        tries.first_wait,
        tries.longest_wait,
    )
}

pub(super) fn password_username_limit(tries: &PasswordTrySettings) -> FixedRateLimit {
    FixedRateLimit::doubling(
        tries.within,
        tries.per_name,
        tries.first_wait,
        tries.longest_wait_per_name,
    )
}

async fn check_in_slot(
    identity: Arc<Identity>,
    (address_key, username_key): (LimiterKey, LimiterKey),
    username: String,
    password: Secret<String>,
    // Holding the slot until a failure is counted bounds the failures counted past a limit.
    _slot: OwnedSemaphorePermit,
) -> Result<String, PasswordAttemptError> {
    // A key's wait can start while this sign-in waits for its slot.
    check_two_rate_limits(identity.rate_limits.as_ref(), &address_key, &username_key)
        .await
        .map_err(PasswordAttemptError::CheckedRateLimit)?;
    let account_id = identity
        .account_store
        .check_password(None, &username, &password)
        .await
        .map_err(PasswordAttemptError::Internal)?;
    let Some(account_id) = account_id else {
        hit_two_rate_limits(
            identity.rate_limits.as_ref(),
            (
                &address_key,
                &password_address_limit(&identity.settings.password.tries),
            ),
            (
                &username_key,
                &password_username_limit(&identity.settings.password.tries),
            ),
        )
        .await
        .map_err(PasswordAttemptError::HitRateLimit)?;
        return Err(PasswordAttemptError::WrongCredentials);
    };
    Ok(account_id)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RefreshTransport<'a> {
    BrowserInternal,
    OAuthToken {
        client_id: &'a str,
        target_tenant: Option<&'a str>,
    },
}

impl<'a> RefreshTransport<'a> {
    fn target_tenant(self) -> Option<&'a str> {
        match self {
            Self::BrowserInternal => None,
            Self::OAuthToken { target_tenant, .. } => target_tenant,
        }
    }
}

enum DiscoveredOwner {
    AgentSignIn {
        id: Uuid,
        account_id: Uuid,
        tenant_id: Uuid,
    },
    PersonSignIn {
        id: Uuid,
        account_id: Uuid,
        tenant_id: Uuid,
    },
    Session {
        id: Uuid,
        account_id: Uuid,
    },
}

enum LockedOwner {
    AgentSignIn(Box<agent_sign_in::Model>),
    PersonSignIn(Model),
    Session(session_entity::Model),
}

impl LockedOwner {
    fn kind(&self) -> RefreshOwnerKind {
        match self {
            Self::AgentSignIn(_) => RefreshOwnerKind::AgentSignIn,
            Self::PersonSignIn(_) => RefreshOwnerKind::PersonSignIn,
            Self::Session(_) => RefreshOwnerKind::Session,
        }
    }

    fn id(&self) -> Uuid {
        match self {
            Self::AgentSignIn(row) => row.id,
            Self::PersonSignIn(row) => row.id,
            Self::Session(row) => row.id,
        }
    }

    fn account_id(&self) -> Uuid {
        match self {
            Self::AgentSignIn(row) => row.account_id,
            Self::PersonSignIn(row) => row.account_id,
            Self::Session(row) => row.account_id,
        }
    }

    fn tenant_id(&self) -> Option<Uuid> {
        match self {
            Self::AgentSignIn(row) => Some(row.tenant_id),
            Self::PersonSignIn(row) => Some(row.tenant_id),
            Self::Session(_) => None,
        }
    }

    fn matches_current_hash(&self, hash: &str) -> bool {
        match self {
            Self::AgentSignIn(row) => row.refresh_token_hash.as_deref() == Some(hash),
            Self::PersonSignIn(row) => row.refresh_token_hash == hash,
            Self::Session(row) => row.refresh_token_hash.as_deref() == Some(hash),
        }
    }

    fn matches_history(&self, history: &refresh_token_history::Model) -> bool {
        match self {
            Self::AgentSignIn(row) => history.agent_sign_in_id == Some(row.id),
            Self::PersonSignIn(row) => history.person_sign_in_id == Some(row.id),
            Self::Session(row) => history.session_id == Some(row.id),
        }
    }

    fn successor_context(&self, replaced_hash: &Secret<String>) -> SuccessorContext {
        SuccessorContext::builder()
            .owner_kind(self.kind())
            .owner_id(self.id())
            .account_id(self.account_id())
            .tenant_id(self.tenant_id())
            .replaced_token_hash(replaced_hash.expose().clone())
            .build()
    }

    fn token_subject(&self, state: &AuthState) -> TokenSubject {
        let token_kind = match self {
            Self::AgentSignIn(_) => TokenKind::AgentSignIn,
            Self::PersonSignIn(_) => TokenKind::PersonSignIn,
            Self::Session(_) => TokenKind::BrowserSession,
        };
        TokenSubject::builder()
            .account(self.account_id())
            .sign_in(self.id())
            .kind(token_kind.clone())
            .tenant(self.tenant_id())
            .audiences(token_audiences(state, token_kind))
            .build()
    }

    fn history_expiry(&self, browser_idle: Duration) -> Result<DateTimeWithTimeZone, DbErr> {
        match self {
            Self::AgentSignIn(row) => row
                .refresh_expires_at
                .ok_or_else(|| DbErr::Type("sign-in without a refresh expiry".into())),
            Self::PersonSignIn(row) => Ok(row.expires_at),
            Self::Session(row) => stored_time(wire_time(row.last_used_at) + millis(browser_idle)),
        }
    }

    fn check_target_tenant(&self, target: Option<&str>) -> Result<(), LoginError> {
        let Some(target) = target else {
            return Ok(());
        };
        match self.tenant_id() {
            Some(bound) if bound.to_string() == target => Ok(()),
            _ => Err(LoginError::InvalidTarget),
        }
    }

    async fn check_transport(
        &self,
        transaction: &DatabaseTransaction,
        transport: RefreshTransport<'_>,
    ) -> Result<(), LoginError> {
        match self {
            Self::Session(_) => match transport {
                RefreshTransport::BrowserInternal => Ok(()),
                RefreshTransport::OAuthToken { .. } => Err(LoginError::Unauthorized),
            },
            Self::PersonSignIn(_) => {
                if matches!(
                    transport,
                    RefreshTransport::OAuthToken {
                        client_id: CLI_CLIENT_ID,
                        ..
                    }
                ) {
                    Ok(())
                } else {
                    Err(LoginError::Unauthorized)
                }
            }
            Self::AgentSignIn(row) => {
                let RefreshTransport::OAuthToken { client_id, .. } = transport else {
                    return Err(LoginError::Unauthorized);
                };
                let client = OAuthClientRepository::new(transaction)
                    .by_client_id(client_id)
                    .await?
                    .ok_or(LoginError::Unauthorized)?;
                if client.id == row.oauth_client_id {
                    Ok(())
                } else {
                    Err(LoginError::Unauthorized)
                }
            }
        }
    }

    async fn require_live(
        &self,
        state: &AuthState,
        transaction: &DatabaseTransaction,
        now: i64,
    ) -> Result<(), LiveCheckError> {
        match self {
            Self::AgentSignIn(row) => {
                if row.ended_at.is_some() || !holds_current_refresh(row, now) {
                    return Err(LoginError::Unauthorized.into());
                }
                linked_person(transaction, row.account_id, &row.tenant_id.to_string())
                    .await
                    .map_err(LoginError::from)?
                    .ok_or(LoginError::Unauthorized)?;
                Ok(())
            }
            Self::PersonSignIn(row) => {
                require_active_sign_in(
                    transaction,
                    &row.tenant_id.to_string(),
                    (state.identity.tokens.issuer(), state.settings.cli_idle),
                    row,
                    now,
                )
                .await
            }
            Self::Session(row) => {
                let cutoff = session_idle_cutoff(now, state.settings.browser_idle)
                    .map_err(LoginError::from)?;
                if row.ended_at.is_some() || row.last_used_at <= cutoff {
                    return Err(LoginError::SessionEnded.into());
                }
                Ok(())
            }
        }
    }

    async fn end_on_late_reuse(
        &self,
        transaction: &DatabaseTransaction,
        state: &AuthState,
        now: i64,
    ) -> Result<(), LoginError> {
        match self {
            Self::AgentSignIn(row) => {
                let ending = super::agent_ending::AgentEnding::new(now, "refresh_reused", None);
                if end_agent_sign_ins(transaction, &[row.id], ending.clone()).await? > 0 {
                    super::agent_notices::append_connection_notice(
                        &state.library,
                        transaction,
                        row,
                        &ending,
                    )
                    .await
                    .map_err(anyhow::Error::from)?;
                }
            }
            Self::PersonSignIn(row) => {
                let _ = end_person_sign_ins(
                    transaction,
                    &[row.id],
                    now,
                    CliSignInEndReason::RefreshReused,
                )
                .await?;
            }
            Self::Session(row) => {
                let _ = end_locked_browser_session(transaction, row, now, REFRESH_REUSED_REASON)
                    .await?;
            }
        }
        Ok(())
    }
}

pub(crate) async fn refresh_browser_session(
    state: &AuthState,
    database: &Database,
    token: &str,
) -> Result<Tokens, LoginError> {
    refresh_with_transport(state, database, token, RefreshTransport::BrowserInternal).await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RefreshContext<'a> {
    state: &'a AuthState,
    transaction: &'a DatabaseTransaction,
    transport: RefreshTransport<'a>,
    hash: &'a Secret<String>,
    now: i64,
}

#[derive(Debug, Error)]
enum LiveCheckError {
    #[error(transparent)]
    CommitAndReturn(LoginError),
    #[error(transparent)]
    Login(#[from] LoginError),
}

impl From<DbErr> for LiveCheckError {
    fn from(error: DbErr) -> Self {
        Self::Login(LoginError::Database(error))
    }
}

fn stored_end_reason(row: &Model) -> Result<CliSignInEndReason, LoginError> {
    row.end_reason
        .as_deref()
        .and_then(decode_end_reason)
        .ok_or_else(|| anyhow!("missing or invalid person_sign_in end_reason").into())
}

fn ended_cli_login_error(
    device: &str,
    reason: CliSignInEndReason,
    (issuer, idle): (&str, Duration),
) -> LoginError {
    match reason {
        CliSignInEndReason::Expired => LoginError::Unauthorized,
        reason => LoginError::CliSignInEnded {
            device: device.to_owned(),
            reason,
            host: cli_host(issuer),
            idle,
        },
    }
}

async fn finish_live_refresh(
    database: &Database,
    transaction: DatabaseTransaction,
    result: Result<Tokens, LiveCheckError>,
) -> Result<Tokens, LoginError> {
    match result {
        Ok(tokens) => {
            database.commit_write(transaction).await?;
            Ok(tokens)
        }
        Err(LiveCheckError::CommitAndReturn(error)) => {
            database.commit_write(transaction).await?;
            Err(error)
        }
        Err(LiveCheckError::Login(error)) => Err(error),
    }
}

pub(crate) async fn refresh_with_transport(
    state: &AuthState,
    database: &Database,
    token: &str,
    transport: RefreshTransport<'_>,
) -> Result<Tokens, LoginError> {
    let transaction = database.begin_write().await?;
    let hash = Secret::from(sha256_hex(token));
    let discovery_now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let discovered = discover_refresh_owner(&transaction, &hash, discovery_now)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    let discovery_context = RefreshContext::builder()
        .state(state)
        .transaction(&transaction)
        .transport(transport)
        .hash(&hash)
        .now(discovery_now)
        .build();
    let locked = lock_discovered_owner(&discovery_context, discovered).await?;
    // Read `now` after acquiring the parent lock so concurrent rotations do not predate us.
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let context = RefreshContext {
        now,
        ..discovery_context
    };
    if locked.matches_current_hash(hash.expose()) {
        let result = renew_locked_owner(&context, locked, token).await;
        return finish_live_refresh(database, transaction, result).await;
    }
    let Some(history) = RefreshTokenHistoryRepository::builder()
        .connection(&transaction)
        .build()
        .by_hash(hash.expose(), now)
        .await?
        .filter(|row| locked.matches_history(row))
    else {
        return Err(LoginError::Unauthorized);
    };
    locked.check_target_tenant(transport.target_tenant())?;
    let rotated_at = wire_time(history.rotated_at);
    let reused_until = rotated_at.saturating_add(millis(state.settings.refresh_reuse));
    if rotated_at <= now && now < reused_until {
        let result = replay_within_grace(&context, &locked, &history).await;
        return finish_live_refresh(database, transaction, result).await;
    }
    if now >= reused_until {
        locked.end_on_late_reuse(&transaction, state, now).await?;
        database.commit_write(transaction).await?;
    }
    Err(LoginError::Unauthorized)
}

/// Answers the current token: rotates it, except an unattended run's.
async fn renew_locked_owner(
    context: &RefreshContext<'_>,
    locked: LockedOwner,
    presented: &str,
) -> Result<Tokens, LiveCheckError> {
    locked
        .check_transport(context.transaction, context.transport)
        .await?;
    locked.check_target_tenant(context.transport.target_tenant())?;
    locked
        .require_live(context.state, context.transaction, context.now)
        .await?;
    mark_owner_close_used(context, &locked).await?;
    // Runs on separate machines share one stored credential, so it is never replaced.
    if matches!(&locked, LockedOwner::AgentSignIn(row) if is_unattended_run(row)) {
        return issue_and_touch(context, &locked, Secret::from(presented.to_owned())).await;
    }
    let refresh_token = new_refresh_token().map_err(LoginError::from)?;
    let tokens = issue_tokens(
        context.state,
        locked.token_subject(context.state),
        refresh_token.clone(),
        context.now,
    )?;
    let sealed = context
        .state
        .identity
        .tokens
        .seal_refresh_successor(
            &locked.successor_context(context.hash),
            &refresh_token,
            context.now,
        )
        .map_err(LoginError::from)?;
    insert_refresh_history(
        context.transaction,
        &locked,
        context.hash,
        sealed,
        (context.now, context.state.settings.browser_idle),
    )
    .await?;
    update_rotated_owner(
        context.transaction,
        locked,
        &refresh_token,
        context.state,
        context.now,
    )
    .await?;
    Ok(tokens)
}

async fn replay_within_grace(
    context: &RefreshContext<'_>,
    locked: &LockedOwner,
    history: &refresh_token_history::Model,
) -> Result<Tokens, LiveCheckError> {
    locked
        .check_transport(context.transaction, context.transport)
        .await?;
    locked
        .require_live(context.state, context.transaction, context.now)
        .await?;
    mark_owner_close_used(context, locked).await?;
    let sealed = history
        .encrypted_successor
        .as_deref()
        .ok_or_else(|| LoginError::from(anyhow!("missing encrypted refresh successor")))?;
    let successor = context
        .state
        .identity
        .tokens
        .open_refresh_successor(&locked.successor_context(context.hash), sealed)
        .map_err(LoginError::from)?;
    issue_and_touch(context, locked, successor).await
}

async fn mark_owner_close_used(
    context: &RefreshContext<'_>,
    locked: &LockedOwner,
) -> Result<(), LiveCheckError> {
    let account_id = match locked {
        LockedOwner::Session(row) => row.account_id,
        LockedOwner::PersonSignIn(row) => row.account_id,
        LockedOwner::AgentSignIn(_) => return Ok(()),
    };
    mark_waiting_close_used_in(context.transaction, account_id, context.state.clock.now())
        .await
        .map_err(LoginError::from)?;
    Ok(())
}

/// Issues an access token with an unrotated refresh token, and records an agent's use.
async fn issue_and_touch(
    context: &RefreshContext<'_>,
    locked: &LockedOwner,
    refresh_token: Secret<String>,
) -> Result<Tokens, LiveCheckError> {
    let tokens = issue_tokens(
        context.state,
        locked.token_subject(context.state),
        refresh_token,
        context.now,
    )?;
    if let LockedOwner::AgentSignIn(row) = locked {
        AgentSignInRepository::builder()
            .connection(context.transaction)
            .build()
            .touch(
                row,
                context.now,
                context
                    .state
                    .agent_timers
                    .deadline(context.now)
                    .map_err(LoginError::from)?,
            )
            .await?;
    }
    Ok(tokens)
}

async fn insert_refresh_history(
    transaction: &DatabaseTransaction,
    locked: &LockedOwner,
    replaced_hash: &Secret<String>,
    sealed_successor: Vec<u8>,
    (now, browser_idle): (i64, Duration),
) -> Result<(), DbErr> {
    let (agent_sign_in_id, person_sign_in_id, session_id) = match locked {
        LockedOwner::AgentSignIn(row) => (Some(row.id), None, None),
        LockedOwner::PersonSignIn(row) => (None, Some(row.id), None),
        LockedOwner::Session(row) => (None, None, Some(row.id)),
    };
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .insert(refresh_token_history::ActiveModel {
            id: Set(primary_key()),
            token_hash: Set(replaced_hash.expose().clone()),
            agent_sign_in_id: Set(agent_sign_in_id),
            person_sign_in_id: Set(person_sign_in_id),
            session_id: Set(session_id),
            expires_at: Set(locked.history_expiry(browser_idle)?),
            rotated_at: Set(stored_time(now)?),
            encrypted_successor: Set(Some(sealed_successor)),
        })
        .await
}

async fn update_rotated_owner(
    transaction: &DatabaseTransaction,
    locked: LockedOwner,
    refresh_token: &Secret<String>,
    state: &AuthState,
    now: i64,
) -> Result<(), DbErr> {
    let next_hash = sha256_hex(refresh_token.expose());
    match locked {
        LockedOwner::AgentSignIn(row) => {
            let first_used_at = row.first_used_at.unwrap_or(stored_time(now)?);
            let mut model: agent_sign_in::ActiveModel = (*row).into();
            model.first_used_at = Set(Some(first_used_at));
            model.last_used_at = Set(Some(stored_time(now)?));
            model.unused_notified_at = Set(None);
            model.refresh_token_hash = Set(Some(next_hash));
            model.refresh_expires_at = Set(Some(stored_time(
                state
                    .agent_timers
                    .deadline(now)
                    .map_err(|error| DbErr::Custom(error.to_string()))?,
            )?));
            AgentSignInRepository::builder()
                .connection(transaction)
                .build()
                .update(model)
                .await?;
        }
        LockedOwner::PersonSignIn(row) => {
            let current = state.settings.cli_use_at(now);
            let stored = state.settings.cli_use_at(wire_time(row.last_used_at));
            let mut model: ActiveModel = row.into();
            model.refresh_token_hash = Set(next_hash);
            if current > stored {
                model.last_used_at = Set(stored_time(current)?);
            }
            model.expires_at = Set(stored_time(sign_in_expiry(state, now))?);
            PersonSignInRepository::builder()
                .connection(transaction)
                .build()
                .update(model)
                .await?;
        }
        LockedOwner::Session(row) => {
            let mut model: session_entity::ActiveModel = row.into();
            model.refresh_token_hash = Set(Some(next_hash));
            model.last_used_at = Set(stored_time(state.settings.browser_use_at(now))?);
            SessionRepository::builder()
                .connection(transaction)
                .build()
                .update(model)
                .await?;
        }
    }
    Ok(())
}

pub(crate) async fn log_out(
    state: &AuthState,
    database: &Database,
    caller: PersonAccount,
    key: Option<IdempotencyKey>,
) -> Result<(), LoginError> {
    let keyed = key
        .map(|key| {
            let call = RouteCall::builder()
                .method("DELETE")
                .route("/v1/sign-in")
                .object_ids([caller.session_id])
                .build();
            let digest = RequestDigest::route_only(&call).map_err(anyhow::Error::from)?;
            Ok::<_, LoginError>(
                KeyedWrite::builder()
                    .caller(IdempotencyCaller::Account(caller.account_id))
                    .key(key)
                    .call(call)
                    .digest(digest)
                    .received_at(state.clock.now())
                    .build(),
            )
        })
        .transpose()?;
    if let Some(tenant_id) = caller.cli_tenant_id.as_deref() {
        log_out_cli(
            state,
            database,
            caller.account_id,
            tenant_id,
            (caller.session_id, keyed.as_ref()),
        )
        .await
    } else {
        log_out_session(
            state,
            database,
            caller.account_id,
            (caller.session_id, keyed.as_ref()),
        )
        .await
    }
}

async fn log_out_cli(
    state: &AuthState,
    database: &Database,
    account_id: Uuid,
    tenant_id: &str,
    (sign_in_id, keyed): (Uuid, Option<&KeyedWrite>),
) -> Result<(), LoginError> {
    let transaction = database.begin_write().await?;
    let run = match keyed {
        Some(keyed) => match claim_write(&transaction, keyed).await? {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(_) => {
                lock_account_link(&transaction, account_id, tenant_id).await?;
                transaction.rollback().await?;
                return Ok(());
            }
        },
        None => None,
    };
    lock_account_link(&transaction, account_id, tenant_id).await?;
    let sign_in = PersonSignInRepository::builder()
        .connection(&transaction)
        .build()
        .lock_for_no_key_update(sign_in_id)
        .await?
        .filter(|row| row.account_id == account_id)
        .ok_or(LoginError::Unauthorized)?;
    if sign_in.ended_at.is_some() {
        let reason = stored_end_reason(&sign_in)?;
        return Err(ended_cli_login_error(
            &sign_in.device_name,
            reason,
            (state.identity.tokens.issuer(), state.settings.cli_idle),
        ));
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    end_person_sign_ins(
        &transaction,
        &[sign_in.id],
        now,
        CliSignInEndReason::SignedOut,
    )
    .await?;
    if let Some(run) = run {
        run.record(
            &transaction,
            &RecordedOutcome {
                status: 200_u16,
                result_ids: vec![sign_in_id],
                erasure_entry_id: None,
            },
        )
        .await?;
    }
    database.commit_write(transaction).await?;
    Ok(())
}

async fn log_out_session(
    state: &AuthState,
    database: &Database,
    account_id: Uuid,
    (session_id, keyed): (Uuid, Option<&KeyedWrite>),
) -> Result<(), LoginError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let transaction = database.begin_write().await?;
    let run = match keyed {
        Some(keyed) => match claim_write(&transaction, keyed).await? {
            Claim::Fresh(run) => Some(run),
            Claim::Recorded(_) => {
                refuse_inactive_account(&transaction, account_id).await?;
                transaction.rollback().await?;
                return Ok(());
            }
        },
        None => None,
    };
    if AccountRepository::builder()
        .connection(&transaction)
        .build()
        .lock_key_share(account_id)
        .await?
        .is_none()
    {
        return Err(LoginError::Unauthorized);
    }
    refuse_inactive_account(&transaction, account_id).await?;
    if !end_browser_session(&transaction, session_id, now, SIGNED_OUT_REASON).await? {
        return Err(LoginError::Unauthorized);
    }
    if let Some(run) = run {
        run.record(
            &transaction,
            &RecordedOutcome {
                status: 200_u16,
                result_ids: vec![session_id],
                erasure_entry_id: None,
            },
        )
        .await?;
    }
    database.commit_write(transaction).await?;
    Ok(())
}

const DELETE_CLI_SIGN_IN_ROUTE: &str = "/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}";

/// Ends one of the person's CLI sign-ins in the caller's namespace, and answers its row.
pub(crate) async fn delete_cli_sign_in(
    state: &AuthState,
    (caller, account): (&Caller, &str),
    sign_in_id: Uuid,
    key: Option<IdempotencyKey>,
) -> Result<Model, LoginError> {
    let account_id = require_stored_id(account)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let keyed = key
        .map(|key| {
            let call = RouteCall::builder()
                .method("DELETE")
                .route(DELETE_CLI_SIGN_IN_ROUTE)
                .tenant_id(Some(tenant_id))
                .object_ids(vec![sign_in_id])
                .build();
            build_keyed_write(
                IdempotencyCaller::Account(account_id),
                &(),
                key,
                call,
                state.clock.now(),
            )
        })
        .transpose()?;
    let transaction = state.database.begin_write().await?;
    let claim = match keyed.as_ref() {
        Some(keyed) => Some(claim_write(&transaction, keyed).await?),
        None => None,
    };
    let owner = (account_id, tenant_id, sign_in_id);
    if matches!(claim, Some(Claim::Recorded(_))) {
        transaction.rollback().await?;
        return repeated_cli_sign_in_delete(state, caller, owner).await;
    }
    let outcome = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            write
                .begin_operation(caller, WriteOperation::DeleteCliSignIn, CallTarget::None)
                .await?
                .map_err(TenantError::from)?;
            let row = end_owned_cli_sign_in(write, state, owner).await?;
            if let Some(Claim::Fresh(run)) = claim {
                run.record(
                    write.transaction(),
                    &RecordedOutcome {
                        status: 200_u16,
                        result_ids: vec![sign_in_id],
                        erasure_entry_id: None,
                    },
                )
                .await?;
            }
            Ok::<_, LoginError>(row)
        })
        .await
        .map(PreparedWrite::from);
    finish_write(&state.library, transaction, outcome, "CLI sign-in delete").await
}

async fn end_owned_cli_sign_in(
    write: &mut Write<'_>,
    state: &AuthState,
    (account_id, tenant_id, sign_in_id): (Uuid, Uuid, Uuid),
) -> Result<Model, LoginError> {
    let transaction = write.transaction();
    let tenant = tenant_id.to_string();
    let link = lock_account_link(transaction, account_id, &tenant).await?;
    // The lock also returns a removed person's link, and the removal may follow verification.
    active_linked_person(transaction, &tenant, link)
        .await?
        .ok_or(TenantError::NotFound)?;
    let row = PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_owned_for_no_key_update(sign_in_id, account_id, tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    if row.ended_at.is_some() {
        write.finish_without_record();
        return Ok(row);
    }
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    end_person_sign_ins(transaction, &[row.id], now, CliSignInEndReason::SignedOut).await?;
    let record = RecordRef::builder().kind("cli_sign_in").id(row.id).build();
    write.record(
        WriteOperation::DeleteCliSignIn,
        &tenant,
        vec![Refs::builder().record(Some(record)).build()],
    );
    Ok(row)
}

/// A repeated key changes nothing, so this only checks the caller again and reads the row.
async fn repeated_cli_sign_in_delete(
    state: &AuthState,
    caller: &Caller,
    (account_id, tenant_id, sign_in_id): (Uuid, Uuid, Uuid),
) -> Result<Model, LoginError> {
    let read = begin_read(state.database.connection()).await?;
    refuse_inactive_account(&read, account_id).await?;
    require_live_tenant(&read, &caller.tenant_id).await?;
    linked_person(&read, account_id, &caller.tenant_id)
        .await?
        .filter(|person| person.id == caller.person_id)
        .ok_or(TenantError::NotFound)?;
    read.commit().await?;
    authorize_repeat(
        &state.library,
        caller,
        WriteOperation::DeleteCliSignIn,
        CallTarget::None,
    )
    .await
    .map_err(|error| match error {
        SpaceError::Caller(error) => LoginError::Tenant(TenantError::Caller(error)),
        SpaceError::Tenant(error) => LoginError::Tenant(error),
        error => LoginError::Internal(error.into()),
    })?;
    PersonSignInRepository::builder()
        .connection(state.database.connection())
        .build()
        .read_by_id(sign_in_id)
        .await?
        .filter(|row| row.account_id == account_id && row.tenant_id == tenant_id)
        .ok_or_else(|| TenantError::NotFound.into())
}

/// A page of the person's live CLI sign-ins in the caller's namespace, and where the next one starts.
pub(crate) async fn list_cli_sign_ins(
    state: &AuthState,
    (account, tenant): (&str, &str),
    after: Option<(DateTimeWithTimeZone, Uuid)>,
    limit: u16,
) -> Result<(Vec<Model>, Option<KeysetPosition>), LoginError> {
    let owner = (require_stored_id(account)?, require_stored_id(tenant)?);
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let idle_since = now - millis(state.settings.cli_idle);
    let cutoffs = (stored_time(now)?, stored_time(idle_since)?);
    let mut rows = PersonSignInRepository::builder()
        .connection(state.database.connection())
        .build()
        .live_page(owner, cutoffs, after, u64::from(limit) + 1)
        .await?;
    let has_more = rows.len() > usize::from(limit);
    rows.truncate(usize::from(limit));
    let next = rows.last().filter(|_| has_more).map(|row| {
        KeysetPosition::builder()
            .sort_key(SortKey::Time(row.created_at.to_utc().into()))
            .id(row.id)
            .build()
    });
    Ok((rows, next))
}

pub(crate) async fn verify(
    database: &Database,
    claims: Claims,
    settings: &Settings,
    clock: &dyn Clock,
) -> Result<PersonCaller, LoginError> {
    if claims.kind != TokenKind::PersonSignIn {
        return Err(LoginError::Unauthorized);
    }
    let account_id = stored_id(&claims.sub).ok_or(LoginError::Unauthorized)?;
    let sign_in_id = stored_id(&claims.sid).ok_or(LoginError::Unauthorized)?;
    let tenant_id = claims
        .tenant_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(LoginError::Unauthorized)?;
    let now_sys = clock.now();
    let now = unix_millis(now_sys).map_err(anyhow::Error::from)?;
    let (sign_in, now, person, kind, org_role, needs_close_use) = verify_live_cli_sign_in(
        database,
        (account_id, sign_in_id, tenant_id),
        (&claims.iss, settings.cli_idle),
        now,
        clock,
    )
    .await?;
    let current = settings.cli_use_at(now);
    let needs_hour = settings.cli_use_at(wire_time(sign_in.last_used_at)) < current;
    if needs_hour || needs_close_use {
        save_use(database, async |write| {
            if needs_close_use
                && AccountRepository::builder()
                    .connection(write)
                    .build()
                    .lock_key_share(sign_in.account_id)
                    .await?
                    .is_some()
            {
                mark_waiting_close_used_in(write, sign_in.account_id, now_sys).await?;
            }
            if needs_hour {
                let sign_ins = PersonSignInRepository::builder().connection(write).build();
                let used_at = stored_time(current)?;
                sign_ins.touch_last_used(sign_in.id, used_at).await?;
            }
            Ok(())
        })
        .await;
    }
    Ok(PersonCaller::builder()
        .expires_at(
            i64::try_from(claims.exp)
                .ok()
                .and_then(DateTime::from_timestamp_secs),
        )
        .tenant_id(sign_in.tenant_id.to_string())
        .account_id(sign_in.account_id.to_string())
        .person_id(person.id)
        .tenant_kind(kind)
        .org_role(org_role)
        .sign_in(PersonSignIn::Cli(sign_in.id.to_string()))
        .build())
}

async fn verify_live_cli_sign_in(
    database: &Database,
    (account_id, sign_in_id, tenant_id): (Uuid, Uuid, Uuid),
    (issuer, idle): (&str, Duration),
    now: i64,
    clock: &dyn Clock,
) -> Result<(Model, i64, Person, TenantKind, Option<OrgRole>, bool), LoginError> {
    let transaction = database.connection().begin().await?;
    let sign_in = PersonSignInRepository::builder()
        .connection(&transaction)
        .build()
        .read_by_id(sign_in_id)
        .await?
        .filter(|row| row.account_id == account_id && row.tenant_id == tenant_id)
        .ok_or(LoginError::Unauthorized)?;
    refuse_deleted_account(&transaction, sign_in.account_id).await?;
    if !matches!(sign_in.end_reason.as_deref(), Some("removed")) {
        refuse_inactive_account(&transaction, sign_in.account_id).await?;
    }
    if sign_in.ended_at.is_some() {
        let reason = stored_end_reason(&sign_in)?;
        return Err(ended_cli_login_error(
            &sign_in.device_name,
            reason,
            (issuer, idle),
        ));
    }
    if wire_time(sign_in.last_used_at) <= now - millis(idle) {
        transaction.commit().await?;
        let renewed = end_idle_cli_sign_in(database, &sign_in, (issuer, idle), clock).await?;
        let renewed_now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
        if wire_time(renewed.expires_at) <= renewed_now {
            return Err(ended_cli_login_error(
                &renewed.device_name,
                CliSignInEndReason::Expired,
                (issuer, idle),
            ));
        }
        let reopened = database.connection().begin().await?;
        refuse_inactive_account(&reopened, renewed.account_id).await?;
        let (person, kind, org_role) = finish_verified_caller(&reopened, &renewed).await?;
        let needs_close_use = has_unmarked_waiting_close_in(&reopened, renewed.account_id).await?;
        reopened.commit().await?;
        return Ok((
            renewed,
            renewed_now,
            person,
            kind,
            org_role,
            needs_close_use,
        ));
    }
    if wire_time(sign_in.expires_at) <= now {
        return Err(ended_cli_login_error(
            &sign_in.device_name,
            CliSignInEndReason::Expired,
            (issuer, idle),
        ));
    }
    let (person, kind, org_role) = finish_verified_caller(&transaction, &sign_in).await?;
    let needs_close_use = has_unmarked_waiting_close_in(&transaction, sign_in.account_id).await?;
    transaction.commit().await?;
    Ok((sign_in, now, person, kind, org_role, needs_close_use))
}

async fn finish_verified_caller(
    transaction: &DatabaseTransaction,
    sign_in: &Model,
) -> Result<(Person, TenantKind, Option<OrgRole>), LoginError> {
    let tenant_id = sign_in.tenant_id.to_string();
    if !account_has_active_person(transaction, sign_in.account_id, sign_in.tenant_id).await? {
        return Err(LoginError::Unauthorized);
    }
    let kind = tenant_kind(transaction, &tenant_id).await?;
    let (person, org_role) =
        linked_caller_person(transaction, sign_in.account_id, &tenant_id, kind)
            .await?
            .ok_or(LoginError::Unauthorized)?;
    Ok((person, kind, org_role))
}

async fn end_idle_cli_sign_in(
    database: &Database,
    sign_in: &Model,
    origin: (&str, Duration),
    clock: &dyn Clock,
) -> Result<Model, LoginError> {
    // One more try: a rolled-back check saved nothing, and the next one rereads the row.
    for attempt in 1..=2 {
        // A wait for a connection fails here and is never tried again.
        let write = database.begin_write().await?;
        let opened = Instant::now();
        match end_idle_in(database, write, sign_in, origin, clock).await {
            Err(error) if let Some(code) = rolled_back_code(&error) => {
                let open_ms = opened.elapsed().as_millis();
                warn!(code, open_ms, attempt, "sign-in check rolled back");
            }
            answer => return answer,
        }
    }
    Err(LoginError::Internal(
        WriteError::<DbErr>::Timeout(DatabaseTimeout).into(),
    ))
}

async fn end_idle_in(
    database: &Database,
    write: DatabaseTransaction,
    sign_in: &Model,
    (issuer, idle): (&str, Duration),
    clock: &dyn Clock,
) -> Result<Model, LoginError> {
    if let Err(error) =
        lock_account_link(&write, sign_in.account_id, &sign_in.tenant_id.to_string()).await
    {
        if !matches!(error, AccessError::Tenant(TenantError::NotFound)) {
            return Err(error.into());
        }
        let current = PersonSignInRepository::builder()
            .connection(&write)
            .build()
            .read_by_id(sign_in.id)
            .await?
            .filter(|row| {
                row.account_id == sign_in.account_id && row.tenant_id == sign_in.tenant_id
            })
            .ok_or(LoginError::Unauthorized)?;
        if current.ended_at.is_some() {
            let reason = stored_end_reason(&current)?;
            return Err(ended_cli_login_error(
                &current.device_name,
                reason,
                (issuer, idle),
            ));
        }
        if !account_has_active_person(&write, current.account_id, current.tenant_id).await? {
            return Err(LoginError::Unauthorized);
        }
        return Err(TenantError::NotFound.into());
    }
    let locked = PersonSignInRepository::builder()
        .connection(&write)
        .build()
        .lock_for_no_key_update(sign_in.id)
        .await?
        .filter(|row| row.account_id == sign_in.account_id && row.tenant_id == sign_in.tenant_id)
        .ok_or(LoginError::Unauthorized)?;
    if locked.ended_at.is_some() {
        let reason = stored_end_reason(&locked)?;
        return Err(ended_cli_login_error(
            &locked.device_name,
            reason,
            (issuer, idle),
        ));
    }
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    if wire_time(locked.last_used_at) <= now - millis(idle) {
        end_person_sign_ins(&write, &[locked.id], now, CliSignInEndReason::Unused).await?;
        database.commit_write(write).await?;
        return Err(LoginError::CliSignInEnded {
            device: locked.device_name,
            reason: CliSignInEndReason::Unused,
            host: cli_host(issuer),
            idle,
        });
    }
    write.rollback().await?;
    Ok(locked)
}

pub(crate) async fn create_sign_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Uuid,
    person: &Person,
    device_name: &str,
) -> Result<(Uuid, Tokens), LoginError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let id = primary_key();
    let tenant_id = require_stored_id(&person.tenant_id)?;
    let refresh_token = new_refresh_token()?;
    let tokens = issue_tokens(
        state,
        TokenSubject::builder()
            .account(account)
            .sign_in(id)
            .kind(TokenKind::PersonSignIn)
            .tenant(Some(tenant_id))
            .audiences(token_audiences(state, TokenKind::PersonSignIn))
            .build(),
        refresh_token.clone(),
        now,
    )?;
    let created_at = stored_time(now)?;
    let model = ActiveModel {
        id: Set(id),
        account_id: Set(account),
        tenant_id: Set(tenant_id),
        person_id: Set(require_stored_id(&person.id)?),
        device_name: Set(device_name.to_owned()),
        refresh_token_hash: Set(sha256_hex(refresh_token.expose())),
        created_at: Set(created_at),
        last_used_at: Set(created_at),
        expires_at: Set(stored_time(sign_in_expiry(state, now))?),
        ended_at: Set(None),
        end_reason: Set(None),
        fresh_challenge: Set(None),
    };
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    mark_waiting_close_used_in(transaction, account, state.clock.now()).await?;
    Ok((id, tokens))
}

pub(crate) fn token_audiences(state: &AuthState, kind: TokenKind) -> Vec<String> {
    let api = state.identity.tokens.issuer().to_owned();
    match kind {
        TokenKind::AgentSignIn => vec![mcp_resource(&state.bases), api],
        TokenKind::BrowserSession | TokenKind::PersonSignIn => vec![api],
    }
}

pub(crate) fn issue_tokens(
    state: &AuthState,
    subject: TokenSubject,
    refresh_token: Secret<String>,
    now: i64,
) -> Result<Tokens, LoginError> {
    let now_secs = u64::try_from((now / 1000).max(0)).map_err(anyhow::Error::from)?;
    let expires_in = state.settings.access_token_lifetime.as_secs();
    Ok(Tokens::builder()
        .access_token(
            state
                .identity
                .tokens
                .sign(subject, now_secs + expires_in, now)?,
        )
        .refresh_token(refresh_token)
        .expires_in(expires_in)
        .build())
}

pub(crate) fn new_refresh_token() -> anyhow::Result<Secret<String>> {
    Ok(Secret::from(format!("{}{}", random_id()?, random_id()?)))
}

/// When a sign-in's stored refresh token stops: past anything the idle rule can reach, so an
/// unused sign-in ends as unused.
pub(crate) fn sign_in_expiry(state: &AuthState, now: i64) -> i64 {
    let settings = &state.settings;
    let last_token = [
        settings.access_token_lifetime,
        settings.clock.skew,
        settings.refresh_reuse,
    ];
    last_token
        .iter()
        .fold(now + millis(settings.cli_idle), |at, part| {
            at.saturating_add(millis(*part))
        })
}

async fn require_active_sign_in(
    connection: &DatabaseTransaction,
    tenant_id: &str,
    (issuer, idle): (&str, Duration),
    sign_in: &Model,
    now: i64,
) -> Result<(), LiveCheckError> {
    if sign_in.ended_at.is_some() {
        let reason = stored_end_reason(sign_in)?;
        return Err(LiveCheckError::Login(ended_cli_login_error(
            &sign_in.device_name,
            reason,
            (issuer, idle),
        )));
    }
    if wire_time(sign_in.last_used_at) <= now - millis(idle) {
        let _ =
            end_person_sign_ins(connection, &[sign_in.id], now, CliSignInEndReason::Unused).await?;
        return Err(LiveCheckError::CommitAndReturn(
            LoginError::CliSignInEnded {
                device: sign_in.device_name.clone(),
                reason: CliSignInEndReason::Unused,
                host: cli_host(issuer),
                idle,
            },
        ));
    }
    if wire_time(sign_in.expires_at) <= now {
        return Err(LiveCheckError::Login(ended_cli_login_error(
            &sign_in.device_name,
            CliSignInEndReason::Expired,
            (issuer, idle),
        )));
    }
    linked_person(connection, sign_in.account_id, tenant_id)
        .await
        .map_err(LoginError::from)?
        .ok_or(LoginError::Unauthorized)?;
    Ok(())
}

pub(crate) fn cli_sign_in_is_live(row: &Model, now: i64, idle: Duration) -> bool {
    row.ended_at.is_none()
        && wire_time(row.expires_at) > now
        && wire_time(row.last_used_at) > now - millis(idle)
}

pub(crate) fn cli_host(issuer: &str) -> String {
    let Ok(url) = Url::parse(issuer) else {
        return issuer.to_owned();
    };
    if url.scheme() == "http" {
        return url.origin().ascii_serialization();
    }
    let Some(host) = url.host_str() else {
        return issuer.to_owned();
    };
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

async fn lock_discovered_owner(
    context: &RefreshContext<'_>,
    discovered: DiscoveredOwner,
) -> Result<LockedOwner, LoginError> {
    let tx = context.transaction;
    match discovered {
        DiscoveredOwner::Session { id, account_id } => {
            if AccountRepository::builder()
                .connection(tx)
                .build()
                .lock_key_share(account_id)
                .await?
                .is_none()
            {
                return Err(LoginError::Unauthorized);
            }
            refuse_inactive_account(tx, account_id).await?;
            SessionRepository::builder()
                .connection(tx)
                .build()
                .lock_for_update(id)
                .await?
                .map(LockedOwner::Session)
                .ok_or(LoginError::Unauthorized)
        }
        DiscoveredOwner::PersonSignIn {
            id,
            account_id,
            tenant_id,
        } => {
            lock_tenant_member_link(context, (account_id, tenant_id)).await?;
            let row = PersonSignInRepository::builder()
                .connection(tx)
                .build()
                .lock_for_no_key_update(id)
                .await?
                .ok_or(LoginError::Unauthorized)?;
            if !matches!(row.end_reason.as_deref(), Some("removed")) {
                refuse_inactive_account(tx, row.account_id).await?;
            }
            Ok(LockedOwner::PersonSignIn(row))
        }
        DiscoveredOwner::AgentSignIn {
            id,
            account_id,
            tenant_id,
        } => {
            lock_tenant_member_link(context, (account_id, tenant_id)).await?;
            let row = AgentSignInRepository::builder()
                .connection(tx)
                .build()
                .lock_for_update(id)
                .await?
                .ok_or(LoginError::Unauthorized)?;
            if !matches!(row.end_reason.as_deref(), Some("removed" | "left")) {
                refuse_inactive_account(tx, row.account_id).await?;
            }
            Ok(LockedOwner::AgentSignIn(Box::new(row)))
        }
    }
}

async fn lock_tenant_member_link(
    context: &RefreshContext<'_>,
    (account_id, tenant_id): (Uuid, Uuid),
) -> Result<(), LoginError> {
    match lock_account_link_deletion_only(context.transaction, account_id, &tenant_id.to_string())
        .await
    {
        Ok(_) => Ok(()),
        Err(AccessError::Tenant(TenantError::NotFound)) => {
            let (found_account, found_tenant) = missing_tenant_sign_in_account(context).await?;
            if !account_has_active_person(context.transaction, found_account, found_tenant).await? {
                return Err(LoginError::Unauthorized);
            }
            Err(TenantError::NotFound.into())
        }
        Err(error) => Err(error.into()),
    }
}

/// Reads the owning session and account across live hashes and unexpired history in one snapshot.
async fn discover_session_owner_by_refresh_hash(
    transaction: &DatabaseTransaction,
    hash: &str,
    now: i64,
) -> Result<Option<(Uuid, Uuid)>, DbErr> {
    use sea_orm::sea_query::ExprTrait as _;
    let mut current = Query::select()
        .column(session_entity::Column::Id)
        .column(session_entity::Column::AccountId)
        .from(session_entity::Entity)
        .and_where(session_entity::Column::RefreshTokenHash.eq(hash))
        .take();
    let replaced = Query::select()
        .column((session_entity::Entity, session_entity::Column::Id))
        .column((session_entity::Entity, session_entity::Column::AccountId))
        .from(refresh_token_history::Entity)
        .inner_join(
            session_entity::Entity,
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::SessionId,
            ))
            .equals((session_entity::Entity, session_entity::Column::Id)),
        )
        .and_where(
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::TokenHash,
            ))
            .eq(hash),
        )
        .and_where(
            Expr::col((
                refresh_token_history::Entity,
                refresh_token_history::Column::ExpiresAt,
            ))
            .gt(stored_time(now)?),
        )
        .take();
    let query = current.union(UnionType::Distinct, replaced).limit(1).take();
    transaction
        .query_one(&query)
        .await?
        .map(|row| Ok::<_, DbErr>((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .transpose()
}

async fn missing_tenant_sign_in_account(
    context: &RefreshContext<'_>,
) -> Result<(Uuid, Uuid), LoginError> {
    let RefreshTransport::OAuthToken { client_id, .. } = context.transport else {
        return Err(LoginError::Unauthorized);
    };
    let transaction = context.transaction;
    let hash = context.hash.expose();
    if client_id == CLI_CLIENT_ID {
        return PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_refresh_hash(hash)
            .await?
            .filter(|row| cli_sign_in_is_live(row, context.now, context.state.settings.cli_idle))
            .map(|row| (row.account_id, row.tenant_id))
            .ok_or(LoginError::Unauthorized);
    }
    let client = OAuthClientRepository::new(transaction)
        .by_client_id(client_id)
        .await?
        .ok_or(LoginError::Unauthorized)?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_refresh_hash(hash)
        .await?
        .filter(|row| row.oauth_client_id == client.id && holds_current_refresh(row, context.now))
        .map(|row| (row.account_id, row.tenant_id))
        .ok_or(LoginError::Unauthorized)
}

async fn discover_refresh_owner(
    transaction: &DatabaseTransaction,
    hash: &Secret<String>,
    now: i64,
) -> Result<Option<DiscoveredOwner>, LoginError> {
    if let Some((id, account_id)) =
        discover_session_owner_by_refresh_hash(transaction, hash.expose(), now).await?
    {
        return Ok(Some(DiscoveredOwner::Session { id, account_id }));
    }
    let people = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let agents = AgentSignInRepository::builder()
        .connection(transaction)
        .build();
    // Current rows precede history so a concurrent rotation cannot hide its owner.
    if let Some(row) = people.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some(DiscoveredOwner::PersonSignIn {
            id: row.id,
            account_id: row.account_id,
            tenant_id: row.tenant_id,
        }));
    }
    if let Some(row) = agents.read_by_refresh_hash(hash.expose()).await? {
        return Ok(Some(DiscoveredOwner::AgentSignIn {
            id: row.id,
            account_id: row.account_id,
            tenant_id: row.tenant_id,
        }));
    }
    let history = RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .by_hash(hash.expose(), now)
        .await?;
    if let Some(history) = history {
        if let Some(id) = history.person_sign_in_id {
            return Ok(people
                .read_by_id(id)
                .await?
                .map(|row| DiscoveredOwner::PersonSignIn {
                    id: row.id,
                    account_id: row.account_id,
                    tenant_id: row.tenant_id,
                }));
        }
        if let Some(id) = history.agent_sign_in_id {
            return Ok(agents
                .read_by_id(id)
                .await?
                .map(|row| DiscoveredOwner::AgentSignIn {
                    id: row.id,
                    account_id: row.account_id,
                    tenant_id: row.tenant_id,
                }));
        }
    }
    Ok(None)
}

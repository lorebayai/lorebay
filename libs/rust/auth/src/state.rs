use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_config::SectionsError;
use lorebay_core::LibraryState;
use lorebay_database::Database;
use lorebay_storage::{BlobStore, ErasureRegistry};
use lorebay_types::{Bases, Clock, Parts, retention_cutoff_millis};
use typed_builder::TypedBuilder;

use crate::rate_limit::FixedRateLimit;
use crate::{
    AccountStore, BotCheck, ClientDocumentSource, Config, Identity, NoBotCheck, SignInMethod,
    SignUpPolicy, TokenVerifier, default_client_document_source,
};

/// Holds the bootstrap org's ID once startup has made or found it.
#[derive(Clone, Debug, Default)]
pub struct OrgTenant(Arc<OnceLock<String>>);

impl OrgTenant {
    /// A second assignment is an internal startup error.
    pub fn set(&self, id: String) -> Result<()> {
        self.0
            .set(id)
            .map_err(|_| anyhow::anyhow!("org tenant is already set"))
    }

    pub fn get(&self) -> Option<&str> {
        self.0.get().map(String::as_str)
    }
}

/// Where an organization's people come from.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PeopleSource {
    #[default]
    Accounts,
    UsersFile,
}

/// Whether the configured notifier can deliver setup-link confirms.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConfirmLinkEmail(pub bool);

const DEFAULT_SIGN_IN_RETENTION: Duration = Duration::from_secs(30 * 86_400);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSignInTimers {
    pub unused: Duration,
    pub disconnect: Duration,
    #[builder(default = DEFAULT_SIGN_IN_RETENTION)]
    pub retention: Duration,
}

impl AgentSignInTimers {
    pub(crate) fn deadline(&self, last_use: i64) -> Result<i64> {
        last_use
            .checked_add(i64::try_from(self.disconnect.as_millis())?)
            .context("agent inactivity deadline overflow")
    }

    pub(crate) fn retention_cutoff(&self, clock: &dyn Clock) -> Result<i64> {
        Ok(retention_cutoff_millis(clock.now(), self.retention)?)
    }
}

/// What the auth routes' handlers share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuthState {
    pub org_tenant: OrgTenant,
    pub database: Database,
    pub library: LibraryState,
    #[builder(default = None)]
    _database_account_library: Option<Arc<LibraryState>>,
    pub erasure: ErasureRegistry,
    pub blobs: Arc<dyn BlobStore>,
    pub identity: Arc<Identity>,
    pub token_verifier: Arc<dyn TokenVerifier>,
    pub sign_up_policy: Arc<dyn SignUpPolicy>,
    #[builder(default = Arc::new(NoBotCheck))]
    pub(crate) bot_check: Arc<dyn BotCheck>,
    pub(crate) client_document_source: Arc<dyn ClientDocumentSource>,
    #[builder(default = Vec::new())]
    pub(crate) sign_in_methods: Vec<Arc<dyn SignInMethod>>,
    pub clock: Arc<dyn Clock>,
    pub agent_timers: AgentSignInTimers,
    pub config: Config,
    /// Canonical surface addresses supplied as [`Bases`] in Parts.
    pub bases: Bases,
    #[builder(default = PeopleSource::Accounts)]
    pub people_source: PeopleSource,
    #[builder(default = ConfirmLinkEmail::default())]
    pub confirm_link_email: ConfirmLinkEmail,
}

impl AuthState {
    pub fn account_store(&self) -> &dyn AccountStore {
        self.identity.account_store.as_ref()
    }
}

impl Debug for AuthState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("AuthState")
    }
}

/// Fails with the missing part's name when the host has not finished assembling state.
pub fn state(parts: &Parts) -> Result<AuthState> {
    let config = parts.get::<Config>().context("missing auth Config")?;
    let identity = parts.get::<Arc<Identity>>().context("missing Identity")?;
    let database_account_library = identity
        .database_accounts
        .as_ref()
        .and_then(|_| parts.get::<Arc<LibraryState>>());
    Ok(AuthState::builder()
        .org_tenant(parts.get::<OrgTenant>().context("missing OrgTenant")?)
        .database(parts.get::<Database>().context("missing Database")?)
        .library(
            parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
        )
        .erasure(
            parts
                .get::<ErasureRegistry>()
                .context("missing ErasureRegistry")?,
        )
        .blobs(
            parts
                .get::<Arc<dyn BlobStore>>()
                .context("missing BlobStore")?,
        )
        .identity(identity)
        ._database_account_library(database_account_library)
        .token_verifier(
            parts
                .get::<Arc<dyn TokenVerifier>>()
                .context("missing TokenVerifier")?,
        )
        .sign_up_policy(
            parts
                .get::<Arc<dyn SignUpPolicy>>()
                .context("missing SignUpPolicy")?,
        )
        .bot_check(
            parts
                .get::<Arc<dyn BotCheck>>()
                .unwrap_or_else(|| Arc::new(NoBotCheck)),
        )
        .client_document_source(client_document_source(parts)?)
        .sign_in_methods(
            parts
                .get::<Vec<Arc<dyn SignInMethod>>>()
                .unwrap_or_default(),
        )
        .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
        .agent_timers(
            parts
                .get::<AgentSignInTimers>()
                .context("missing AgentSignInTimers")?,
        )
        .bases(parts.get::<Bases>().context("missing Bases")?)
        .people_source(parts.get::<PeopleSource>().unwrap_or_default())
        .confirm_link_email(parts.get::<ConfirmLinkEmail>().unwrap_or_default())
        .config(config)
        .build())
}

pub(crate) fn rate_window(limit: u32, seconds: u64, key: &'static str) -> Result<FixedRateLimit> {
    let limit = NonZeroU32::new(limit).ok_or_else(|| SectionsError::Invalid {
        key: key.into(),
        reason: "must be positive".into(),
    })?;
    Ok(FixedRateLimit::new(Duration::from_secs(seconds), limit))
}

fn client_document_source(parts: &Parts) -> Result<Arc<dyn ClientDocumentSource>> {
    parts
        .get::<Arc<dyn ClientDocumentSource>>()
        .map_or_else(default_client_document_source, Ok)
}

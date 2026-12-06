use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_config::SectionsError;
use lorebay_core::LibraryState;
use lorebay_database::Database;
use lorebay_http::RateLimitStore;
use lorebay_types::{Clock, Parts, PublicUrl};
use typed_builder::TypedBuilder;

use crate::rate_limit::FixedRateLimit;
use crate::{Config, ConsentPages, Identity};

// TODO(#349): remove this handle when addresses resolve the namespace.
// TODO(#351): remove this handle when sign-ins bind their tenant.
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

/// What the auth routes' handlers share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuthState {
    pub org_tenant: OrgTenant,
    pub database: Database,
    pub library: LibraryState,
    pub identity: Arc<Identity>,
    pub consent_pages: Arc<dyn ConsentPages>,
    pub rate_limits: Arc<dyn RateLimitStore>,
    pub clock: Arc<dyn Clock>,
    pub config: Config,
    /// The public origin supplied as [`PublicUrl`] in Parts.
    pub public_url: String,
}

impl Debug for AuthState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("AuthState")
    }
}

/// Fails with the missing part's name when the host has not finished assembling state.
pub fn state(parts: &Parts) -> Result<AuthState> {
    let config = parts.get::<Config>().context("missing auth Config")?;
    rate_window(
        config.registration_rate_limit,
        config.registration_rate_window_seconds,
        "registration_rate_limit",
    )?;
    Ok(AuthState::builder()
        .org_tenant(parts.get::<OrgTenant>().context("missing OrgTenant")?)
        .database(parts.get::<Database>().context("missing Database")?)
        .library(
            parts
                .get::<LibraryState>()
                .context("missing LibraryState")?,
        )
        .identity(parts.get::<Arc<Identity>>().context("missing Identity")?)
        .consent_pages(
            parts
                .get::<Arc<dyn ConsentPages>>()
                .context("missing ConsentPages")?,
        )
        .rate_limits(
            parts
                .get::<Arc<dyn RateLimitStore>>()
                .context("missing RateLimitStore")?,
        )
        .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
        .public_url(parts.get::<PublicUrl>().context("missing public URL")?.0)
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

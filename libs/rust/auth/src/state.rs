use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_config::ConfigError;
use lorebay_core::LibraryState;
use lorebay_http::RateLimitStore;
use lorebay_types::{Clock, Parts};
use sea_orm::DatabaseConnection;
use typed_builder::TypedBuilder;

use crate::domain::token::TokenSigner;
use crate::rate_limit::FixedRateLimit;
use crate::{Config, ConsentPages, Identity, UserStore};

/// What the auth routes' handlers share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuthState {
    pub database: DatabaseConnection,
    pub library: LibraryState,
    pub identity: Arc<Identity>,
    pub consent_pages: Arc<dyn ConsentPages>,
    pub rate_limits: Arc<dyn RateLimitStore>,
    pub clock: Arc<dyn Clock>,
    pub config: Config,
}

impl Debug for AuthState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("AuthState")
    }
}

impl Identity {
    pub fn new(
        config: Config,
        directory: &Path,
        users: Arc<dyn UserStore>,
        rate_limits: Arc<dyn RateLimitStore>,
    ) -> Result<Self> {
        Ok(Self::builder()
            .user_store(users)
            .signer(TokenSigner::load(directory, &config.public_url)?)
            .rate_limits(rate_limits)
            .login_window(rate_window(
                config.login_rate_limit,
                config.login_rate_window_seconds,
                "login_rate_limit",
            )?)
            .device_window(rate_window(
                config.device_rate_limit,
                config.device_rate_window_seconds,
                "device_rate_limit",
            )?)
            .device_verification_window(rate_window(
                config.device_verification_rate_limit,
                config.device_verification_rate_window_seconds,
                "device_verification_rate_limit",
            )?)
            .config(config)
            .build())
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
        .database(
            parts
                .get::<DatabaseConnection>()
                .context("missing DatabaseConnection")?,
        )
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
        .config(config)
        .build())
}

fn rate_window(limit: u32, seconds: u64, key: &'static str) -> Result<FixedRateLimit> {
    let limit =
        NonZeroU32::new(limit).ok_or_else(|| ConfigError::invalid(key, "must be positive"))?;
    Ok(FixedRateLimit::new(Duration::from_secs(seconds), limit))
}
